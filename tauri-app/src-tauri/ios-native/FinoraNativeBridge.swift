import AVFoundation
import CoreImage
import LocalAuthentication
import ObjectiveC.runtime
import PhotosUI
import UIKit
import WebKit

private let finoraLockKey = "finora_app_lock_enabled"

struct FinoraQrError: Error {
  let message: String
}

@objc(FinoraNativeBridge)
final class FinoraNativeBridge: NSObject, WKScriptMessageHandler {
  static let shared = FinoraNativeBridge()
  private weak var activeWebView: WKWebView?
  private var lastBackgroundAt: Date?
  private var hooked = false
  private var observersInstalled = false

  @objc static func bootstrap() {
    shared.installWebViewHook()
    shared.installLifecycleObservers()
  }

  private func installWebViewHook() {
    guard !hooked else { return }
    hooked = true
    let origSel = #selector(WKWebView.init(frame:configuration:))
    let swizSel = #selector(WKWebView.finora_init(frame:configuration:))
    guard
      let origMethod = class_getInstanceMethod(WKWebView.self, origSel),
      let swizMethod = class_getInstanceMethod(WKWebView.self, swizSel)
    else { return }
    method_exchangeImplementations(origMethod, swizMethod)
  }

  private func installLifecycleObservers() {
    guard !observersInstalled else { return }
    observersInstalled = true
    NotificationCenter.default.addObserver(
      self,
      selector: #selector(handleDidEnterBackground),
      name: UIApplication.didEnterBackgroundNotification,
      object: nil
    )
    NotificationCenter.default.addObserver(
      self,
      selector: #selector(handleWillEnterForeground),
      name: UIApplication.willEnterForegroundNotification,
      object: nil
    )
  }

  @objc private func handleDidEnterBackground() {
    guard UserDefaults.standard.bool(forKey: finoraLockKey) else { return }
    lastBackgroundAt = Date()
    evalJs("window.dispatchEvent(new CustomEvent('finora-app-background'))")
  }

  @objc private func handleWillEnterForeground() {
    guard UserDefaults.standard.bool(forKey: finoraLockKey) else { return }
    let elapsedMs: Int
    if let bg = lastBackgroundAt {
      elapsedMs = max(0, Int(Date().timeIntervalSince(bg) * 1000))
    } else {
      elapsedMs = 0
    }
    evalJs("window.dispatchEvent(new CustomEvent('finora-app-resume',{detail:{elapsed_ms:\(elapsedMs)}}))")
  }

  private func bioAvailableNow() -> Bool {
    let ctx = LAContext()
    var err: NSError?
    return ctx.canEvaluatePolicy(.deviceOwnerAuthentication, error: &err)
  }

  func configure(userContentController ucc: WKUserContentController) {
    ucc.removeScriptMessageHandler(forName: "finoraBio")
    ucc.removeScriptMessageHandler(forName: "finoraQr")
    ucc.add(self, name: "finoraBio")
    ucc.add(self, name: "finoraQr")

    let bioAvail = bioAvailableNow() ? "true" : "false"
    let bioOn = UserDefaults.standard.bool(forKey: finoraLockKey) ? "true" : "false"
    let js = """
    (function() {
      let _avail = \(bioAvail);
      let _enabled = \(bioOn);
      window.FinoraBio = {
        isAvailable: function() { return _avail; },
        isEnabled: function() { return _enabled; },
        setEnabled: function(v) {
          _enabled = Boolean(v);
          window.webkit?.messageHandlers?.finoraBio?.postMessage({ action: 'setEnabled', enabled: _enabled });
        },
        authenticate: function(title, subtitle, cancelLabel) {
          window.webkit?.messageHandlers?.finoraBio?.postMessage({
            action: 'authenticate',
            title: String(title || 'Finora'),
            subtitle: String(subtitle || ''),
            cancelLabel: String(cancelLabel || 'Cancel')
          });
        }
      };
      window.FinoraQrScanner = {
        open: function() {
          window.webkit?.messageHandlers?.finoraQr?.postMessage({ action: 'open' });
        }
      };
      window.addEventListener('finora-bio-state', function(e) {
        if (e && e.detail) {
          if (typeof e.detail.available === 'boolean') _avail = e.detail.available;
          if (typeof e.detail.enabled === 'boolean') _enabled = e.detail.enabled;
        }
      });
    })();
    """
    let script = WKUserScript(source: js, injectionTime: .atDocumentStart, forMainFrameOnly: true)
    ucc.addUserScript(script)
  }

  func attach(webView: WKWebView) {
    activeWebView = webView
    let avail = bioAvailableNow() ? "true" : "false"
    let on = UserDefaults.standard.bool(forKey: finoraLockKey) ? "true" : "false"
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
      self?.evalJs("window.dispatchEvent(new CustomEvent('finora-bio-state',{detail:{available:\(avail),enabled:\(on)}}))")
    }
  }

  func evalJs(_ script: String) {
    DispatchQueue.main.async { [weak self] in
      self?.activeWebView?.evaluateJavaScript(script, completionHandler: nil)
    }
  }

  func emitEvent(name: String, detail: [String: Any]) {
    guard let data = try? JSONSerialization.data(withJSONObject: detail),
          let json = String(data: data, encoding: .utf8)
    else { return }
    evalJs("window.dispatchEvent(new CustomEvent('\(name)',{detail:\(json)}))")
  }

  func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
    guard let body = message.body as? [String: Any],
          let action = body["action"] as? String
    else { return }

    if message.name == "finoraBio" {
      switch action {
      case "setEnabled":
        let enabled = body["enabled"] as? Bool ?? false
        UserDefaults.standard.set(enabled, forKey: finoraLockKey)
      case "authenticate":
        let subtitle = (body["subtitle"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
        let reason = (subtitle?.isEmpty == false) ? subtitle! : "Unlock Finora"
        authenticate(reason: reason)
      default:
        break
      }
    } else if message.name == "finoraQr" && action == "open" {
      DispatchQueue.main.async { [weak self] in
        self?.presentQrScanner()
      }
    }
  }

  private func authenticate(reason: String) {
    let ctx = LAContext()
    var err: NSError?
    guard ctx.canEvaluatePolicy(.deviceOwnerAuthentication, error: &err) else {
      emitEvent(name: "finora-bio-result", detail: ["ok": false, "error": err?.localizedDescription ?? "Biometrics unavailable"])
      return
    }
    ctx.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: reason) { [weak self] success, evalErr in
      if success {
        self?.emitEvent(name: "finora-bio-result", detail: ["ok": true, "error": ""])
      } else {
        let code = (evalErr as NSError?)?.code
        let cancelled = code == LAError.userCancel.rawValue || code == LAError.systemCancel.rawValue || code == LAError.appCancel.rawValue
        self?.emitEvent(
          name: "finora-bio-result",
          detail: ["ok": false, "error": cancelled ? "cancelled" : (evalErr?.localizedDescription ?? "Authentication failed")]
        )
      }
    }
  }

  private func topViewController() -> UIViewController? {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    let window = scenes.flatMap { $0.windows }.first(where: { $0.isKeyWindow }) ?? scenes.first?.windows.first
    var vc = window?.rootViewController
    while let presented = vc?.presentedViewController {
      vc = presented
    }
    return vc
  }

  private func presentQrScanner() {
    guard let host = topViewController() else {
      emitEvent(name: "finora-qr-result", detail: ["ok": false, "error": "Unable to open camera"])
      return
    }
    let scanner = FinoraQrScannerVC { [weak self] result in
      switch result {
      case .success(let value):
        self?.emitEvent(name: "finora-qr-result", detail: ["ok": true, "value": value])
      case .failure(let err):
        self?.emitEvent(name: "finora-qr-result", detail: ["ok": false, "error": err.message])
      }
    }
    scanner.modalPresentationStyle = .fullScreen
    host.present(scanner, animated: true)
  }
}

private extension WKWebView {
  @objc func finora_init(frame: CGRect, configuration: WKWebViewConfiguration) -> WKWebView {
    FinoraNativeBridge.shared.configure(userContentController: configuration.userContentController)
    let wv = self.finora_init(frame: frame, configuration: configuration)
    FinoraNativeBridge.shared.attach(webView: wv)
    return wv
  }
}

// MARK: - Native AVFoundation QR Scanner Modal

final class FinoraQrScannerVC: UIViewController, AVCaptureMetadataOutputObjectsDelegate, PHPickerViewControllerDelegate {
  private let onResult: (Result<String, FinoraQrError>) -> Void
  private let session = AVCaptureSession()
  private var previewLayer: AVCaptureVideoPreviewLayer?
  private var reticleFrame = CGRect.zero
  private let overlayMask = CAShapeLayer()
  private let reticleBorder = CAShapeLayer()
  private let statusLabel = UILabel()
  private let torchBtn = UIButton(type: .system)
  private var hasFinished = false
  private var torchOn = false

  init(onResult: @escaping (Result<String, FinoraQrError>) -> Void) {
    self.onResult = onResult
    super.init(nibName: nil, bundle: nil)
  }

  required init?(coder: NSCoder) {
    fatalError("init(coder:) has not been implemented")
  }

  override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }
  override var supportedInterfaceOrientations: UIInterfaceOrientationMask { .portrait }

  override func viewDidLoad() {
    super.viewDidLoad()
    view.backgroundColor = UIColor(red: 0.027, green: 0.047, blue: 0.086, alpha: 1.0)
    setupCamera()
    setupOverlayUI()
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    previewLayer?.frame = view.bounds
    let side = min(view.bounds.width * 0.68, 260)
    reticleFrame = CGRect(
      x: (view.bounds.width - side) / 2,
      y: (view.bounds.height - side) / 2 - 20,
      width: side,
      height: side
    )
    let outer = UIBezierPath(rect: view.bounds)
    let cutout = UIBezierPath(roundedRect: reticleFrame, cornerRadius: 24)
    outer.append(cutout)
    outer.usesEvenOddFillRule = true
    overlayMask.path = outer.cgPath
    reticleBorder.path = cutout.cgPath
    statusLabel.frame = CGRect(x: 28, y: reticleFrame.maxY + 22, width: view.bounds.width - 56, height: 48)
  }

  override func viewWillDisappear(_ animated: Bool) {
    super.viewWillDisappear(animated)
    stopSession()
  }

  private func setupCamera() {
    let status = AVCaptureDevice.authorizationStatus(for: .video)
    switch status {
    case .authorized:
      configureCaptureSession()
    case .notDetermined:
      AVCaptureDevice.requestAccess(for: .video) { [weak self] granted in
        DispatchQueue.main.async {
          if granted {
            self?.configureCaptureSession()
          } else {
            self?.showCameraDenied()
          }
        }
      }
    default:
      showCameraDenied()
    }
  }

  private func configureCaptureSession() {
    guard let device = AVCaptureDevice.default(for: .video),
          let input = try? AVCaptureDeviceInput(device: device),
          session.canAddInput(input)
    else {
      showCameraDenied()
      return
    }
    session.beginConfiguration()
    session.addInput(input)
    let output = AVCaptureMetadataOutput()
    if session.canAddOutput(output) {
      session.addOutput(output)
      output.setMetadataObjectsDelegate(self, queue: .main)
      if output.availableMetadataObjectTypes.contains(.qr) {
        output.metadataObjectTypes = [.qr]
      }
    }
    session.commitConfiguration()

    let layer = AVCaptureVideoPreviewLayer(session: session)
    layer.videoGravity = .resizeAspectFill
    layer.frame = view.bounds
    view.layer.insertSublayer(layer, at: 0)
    previewLayer = layer
    torchBtn.isHidden = !device.hasTorch

    DispatchQueue.global(qos: .userInitiated).async { [weak self] in
      self?.session.startRunning()
    }
  }

  private func stopSession() {
    if session.isRunning {
      DispatchQueue.global(qos: .userInitiated).async { [weak self] in
        self?.session.stopRunning()
      }
    }
  }

  private func showCameraDenied() {
    statusLabel.text = "Camera unavailable — tap Photos to pick a QR image"
    torchBtn.isHidden = true
  }

  private func setupOverlayUI() {
    overlayMask.fillRule = .evenOdd
    overlayMask.fillColor = UIColor(red: 0.02, green: 0.04, blue: 0.08, alpha: 0.56).cgColor
    view.layer.addSublayer(overlayMask)

    reticleBorder.fillColor = UIColor.clear.cgColor
    reticleBorder.strokeColor = UIColor(red: 0.376, green: 0.647, blue: 0.980, alpha: 1.0).cgColor
    reticleBorder.lineWidth = 3.0
    view.layer.addSublayer(reticleBorder)

    let pillConfig = { (title: String, padV: CGFloat, padH: CGFloat, fontSize: CGFloat, radius: CGFloat) -> UIButton.Configuration in
      var cfg = UIButton.Configuration.filled()
      cfg.baseBackgroundColor = UIColor.white.withAlphaComponent(0.14)
      cfg.baseForegroundColor = .white
      cfg.cornerStyle = .fixed
      cfg.background.cornerRadius = radius
      cfg.contentInsets = NSDirectionalEdgeInsets(top: padV, leading: padH, bottom: padV, trailing: padH)
      var attr = AttributedString(title)
      attr.font = .systemFont(ofSize: fontSize, weight: .semibold)
      cfg.attributedTitle = attr
      return cfg
    }

    let closeBtn = UIButton(type: .system)
    closeBtn.configuration = pillConfig("Cancel", 8, 16, 16, 18)
    closeBtn.addTarget(self, action: #selector(handleCancel), for: .touchUpInside)
    closeBtn.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(closeBtn)

    let photosBtn = UIButton(type: .system)
    photosBtn.configuration = pillConfig("Photos", 8, 16, 15, 18)
    photosBtn.addTarget(self, action: #selector(handlePickPhoto), for: .touchUpInside)
    photosBtn.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(photosBtn)

    torchBtn.configuration = pillConfig("Torch", 10, 22, 15, 22)
    torchBtn.addTarget(self, action: #selector(handleToggleTorch), for: .touchUpInside)
    torchBtn.isHidden = true
    torchBtn.translatesAutoresizingMaskIntoConstraints = false
    view.addSubview(torchBtn)

    statusLabel.text = "Point at the desktop pairing QR code"
    statusLabel.textColor = .white
    statusLabel.font = .systemFont(ofSize: 14.5, weight: .medium)
    statusLabel.textAlignment = .center
    statusLabel.numberOfLines = 2
    view.addSubview(statusLabel)

    NSLayoutConstraint.activate([
      closeBtn.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 12),
      closeBtn.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 16),
      photosBtn.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 12),
      photosBtn.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -16),
      torchBtn.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: -28),
      torchBtn.centerXAnchor.constraint(equalTo: view.centerXAnchor),
    ])
  }

  private func finish(_ result: Result<String, FinoraQrError>) {
    guard !hasFinished else { return }
    hasFinished = true
    stopSession()
    if case .success = result {
      UINotificationFeedbackGenerator().notificationOccurred(.success)
    }
    dismiss(animated: true) { [onResult] in
      onResult(result)
    }
  }

  @objc private func handleCancel() {
    finish(.failure(FinoraQrError(message: "cancelled")))
  }

  @objc private func handleToggleTorch() {
    guard let device = AVCaptureDevice.default(for: .video), device.hasTorch else { return }
    do {
      try device.lockForConfiguration()
      torchOn.toggle()
      device.torchMode = torchOn ? .on : .off
      device.unlockForConfiguration()
      var cfg = torchBtn.configuration
      cfg?.baseBackgroundColor = torchOn
        ? UIColor(red: 0.231, green: 0.510, blue: 0.965, alpha: 0.9)
        : UIColor.white.withAlphaComponent(0.14)
      torchBtn.configuration = cfg
    } catch {}
  }

  @objc private func handlePickPhoto() {
    var config = PHPickerConfiguration()
    config.filter = .images
    config.selectionLimit = 1
    let picker = PHPickerViewController(configuration: config)
    picker.delegate = self
    present(picker, animated: true)
  }

  func metadataOutput(
    _ output: AVCaptureMetadataOutput,
    didOutput metadataObjects: [AVMetadataObject],
    from connection: AVCaptureConnection
  ) {
    guard !hasFinished,
          let obj = metadataObjects.first as? AVMetadataMachineReadableCodeObject,
          let val = obj.stringValue,
          !val.isEmpty
    else { return }
    finish(.success(val))
  }

  func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
    picker.dismiss(animated: true)
    guard let item = results.first?.itemProvider, item.canLoadObject(ofClass: UIImage.self) else { return }
    item.loadObject(ofClass: UIImage.self) { [weak self] obj, _ in
      guard let image = obj as? UIImage,
            let ciImage = CIImage(image: image),
            let detector = CIDetector(ofType: CIDetectorTypeQRCode, context: nil, options: [CIDetectorAccuracy: CIDetectorAccuracyHigh]),
            let feature = detector.features(in: ciImage).first as? CIQRCodeFeature,
            let value = feature.messageString,
            !value.isEmpty
      else {
        DispatchQueue.main.async {
          self?.statusLabel.text = "No QR code found in selected image"
        }
        return
      }
      DispatchQueue.main.async {
        self?.finish(.success(value))
      }
    }
  }
}
