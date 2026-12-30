@echo off
cd /d "%~dp0"
cargo test --workspace --lib --bins > test-results.txt 2>&1
type test-results.txt
pause
