.PHONY: test rust-test rust-run docker-build docker-test docker-ui

rust-test:
	cd backend-rust && cargo test

rust-run:
	FINANCE_FRONTEND_DIST=frontend/static FINANCE_DB_PATH=data/finance-os.sqlite cargo run --manifest-path backend-rust/Cargo.toml

test: rust-test

docker-build:
	docker build -t finance-os .

docker-test:
	cd backend-rust && cargo test

docker-ui:
	docker build -t finance-os .
	docker run --rm --name finance-os-ui --env-file .env -p 127.0.0.1:3000:3000 -v $(PWD)/data:/app/data finance-os
