$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
rustup default stable-x86_64-pc-windows-msvc
if ($LASTEXITCODE) {throw 'Rust setup failed'}
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS = '-C target-feature=+crt-static'
$release = Invoke-RestMethod 'https://api.github.com/repos/ArtifexSoftware/ghostpdl-downloads/releases/latest'
$asset = $release.assets | Where-Object { $_.name -match '^gs\d+w64\.exe$' } | Select-Object -First 1
if (!$asset) {throw 'Windows Ghostscript asset missing'}
Invoke-WebRequest $asset.browser_download_url -OutFile gs.exe
$seven = "$env:ProgramFiles\7-Zip\7z.exe"
& $seven x -y '-ogs-extracted' gs.exe
if ($LASTEXITCODE) {throw 'Ghostscript extract failed'}
$gs = Get-ChildItem gs-extracted -Recurse -Filter gswin64c.exe | Select-Object -First 1
if (!$gs) {throw 'Ghostscript missing'}
$root = if ($gs.Directory.Name -eq 'bin') { $gs.Directory.Parent.FullName } else { throw 'Unexpected layout' }
New-Item -ItemType Directory -Force dist/VectorView/ghostscript | Out-Null
Get-ChildItem $root -Force | Where-Object { $_.Name -notmatch '^\$|^uninst' } | Copy-Item -Destination dist/VectorView/ghostscript -Recurse -Force
$env:VECTORVIEW_TEST_GS = (Resolve-Path dist/VectorView/ghostscript/bin/gswin64c.exe).Path
& $env:VECTORVIEW_TEST_GS --version
if ($LASTEXITCODE) {throw 'Ghostscript failed'}
cargo test --release --target x86_64-pc-windows-msvc
if ($LASTEXITCODE) {throw 'Tests failed'}
cargo build --release --target x86_64-pc-windows-msvc
if ($LASTEXITCODE) {throw 'Build failed'}
Copy-Item target/x86_64-pc-windows-msvc/release/vectorview.exe dist/VectorView/VectorView.exe
New-Item -ItemType Directory -Force dist/VectorView/source | Out-Null
Copy-Item Cargo.toml,Cargo.lock,src,build.ps1,README.txt -Destination dist/VectorView/source -Recurse -Force
Copy-Item README.txt dist/VectorView/
"Ghostscript source: $($release.html_url)" | Set-Content dist/VectorView/Ghostscript-source.txt
