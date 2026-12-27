#import <Foundation/Foundation.h>
#import <LocalAuthentication/LocalAuthentication.h>
#import <Security/Security.h>
#include <string.h>

static NSString *const kFinoraService = @"com.financeos.ledger.touchid";

static void write_cstr(char *buf, size_t cap, NSString *str) {
    if (!buf || cap == 0) return;
    const char *utf8 = str ? [str UTF8String] : "";
    if (!utf8) utf8 = "";
    strlcpy(buf, utf8, cap);
}

int finora_touchid_available(void) {
    @autoreleasepool {
        LAContext *ctx = [[LAContext alloc] init];
        NSError *err = nil;
        if ([ctx canEvaluatePolicy:LAPolicyDeviceOwnerAuthenticationWithBiometrics error:&err]) {
            return 1;
        }
        err = nil;
        if ([ctx canEvaluatePolicy:LAPolicyDeviceOwnerAuthentication error:&err]) {
            return 1;
        }
        return 0;
    }
}

int finora_touchid_save(const char *account_c, const char *token_c, char *err_buf, size_t err_cap) {
    @autoreleasepool {
        if (!account_c || !token_c) {
            write_cstr(err_buf, err_cap, @"Missing account or token");
            return -1;
        }
        NSString *account = [NSString stringWithUTF8String:account_c];
        NSData *tokenData = [[NSString stringWithUTF8String:token_c] dataUsingEncoding:NSUTF8StringEncoding];
        if (!account.length || !tokenData.length) {
            write_cstr(err_buf, err_cap, @"Invalid account or token");
            return -1;
        }

        NSDictionary *query = @{
            (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService: kFinoraService,
            (__bridge id)kSecAttrAccount: account,
        };
        SecItemDelete((__bridge CFDictionaryRef)query);

        NSDictionary *attrs = @{
            (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService: kFinoraService,
            (__bridge id)kSecAttrAccount: account,
            (__bridge id)kSecValueData: tokenData,
            (__bridge id)kSecAttrAccessible: (__bridge id)kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
        };
        OSStatus status = SecItemAdd((__bridge CFDictionaryRef)attrs, NULL);
        if (status != errSecSuccess) {
            write_cstr(err_buf, err_cap, [NSString stringWithFormat:@"Keychain save failed (%d)", (int)status]);
            return (int)status;
        }
        return 0;
    }
}

int finora_touchid_read(const char *account_c, char *out_buf, size_t out_cap, char *err_buf, size_t err_cap) {
    @autoreleasepool {
        if (!account_c || !out_buf || out_cap == 0) {
            write_cstr(err_buf, err_cap, @"Invalid arguments");
            return -1;
        }
        NSString *account = [NSString stringWithUTF8String:account_c];
        if (!account.length) {
            write_cstr(err_buf, err_cap, @"Missing account");
            return -1;
        }

        LAContext *ctx = [[LAContext alloc] init];
        ctx.localizedFallbackTitle = @"Use Password";
        NSError *canErr = nil;
        LAPolicy policy = LAPolicyDeviceOwnerAuthenticationWithBiometrics;
        if (![ctx canEvaluatePolicy:policy error:&canErr]) {
            canErr = nil;
            policy = LAPolicyDeviceOwnerAuthentication;
            if (![ctx canEvaluatePolicy:policy error:&canErr]) {
                write_cstr(err_buf, err_cap, canErr.localizedDescription ?: @"Biometric auth unavailable");
                return -2;
            }
        }

        __block BOOL authed = NO;
        __block NSError *evalErr = nil;
        dispatch_semaphore_t sem = dispatch_semaphore_create(0);
        [ctx evaluatePolicy:policy
            localizedReason:@"Unlock Finora"
                      reply:^(BOOL success, NSError * _Nullable error) {
                          authed = success;
                          evalErr = error;
                          dispatch_semaphore_signal(sem);
                      }];
        dispatch_semaphore_wait(sem, DISPATCH_TIME_FOREVER);

        if (!authed) {
            write_cstr(err_buf, err_cap, evalErr.localizedDescription ?: @"Authentication cancelled");
            return -3;
        }

        NSDictionary *query = @{
            (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService: kFinoraService,
            (__bridge id)kSecAttrAccount: account,
            (__bridge id)kSecReturnData: @YES,
            (__bridge id)kSecMatchLimit: (__bridge id)kSecMatchLimitOne,
        };
        CFTypeRef result = NULL;
        OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &result);
        if (status != errSecSuccess || !result) {
            write_cstr(err_buf, err_cap, [NSString stringWithFormat:@"Keychain token not found (%d)", (int)status]);
            return (int)status;
        }
        NSData *data = (__bridge_transfer NSData *)result;
        NSString *token = [[NSString alloc] initWithData:data encoding:NSUTF8StringEncoding];
        if (!token.length) {
            write_cstr(err_buf, err_cap, @"Empty Keychain token");
            return -4;
        }
        write_cstr(out_buf, out_cap, token);
        return 0;
    }
}

int finora_touchid_delete(const char *account_c) {
    @autoreleasepool {
        if (!account_c) return 0;
        NSString *account = [NSString stringWithUTF8String:account_c];
        NSDictionary *query = @{
            (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
            (__bridge id)kSecAttrService: kFinoraService,
            (__bridge id)kSecAttrAccount: account,
        };
        SecItemDelete((__bridge CFDictionaryRef)query);
        return 0;
    }
}
