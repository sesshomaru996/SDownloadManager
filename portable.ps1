$ErrorActionPreference='Stop'
Set-Location $PSScriptRoot
if (!(Test-Path target/release/rclone.exe) -or !(Test-Path target/release/aria2c.exe)) { .\engines.ps1 }
cargo build --locked --release
if ($LASTEXITCODE) {throw 'Build failed'}
$dir="target/S Download Manager"
New-Item -ItemType Directory -Force "$dir/licenses" | Out-Null
if ((Test-Path -LiteralPath "$dir/data") -and (Get-ChildItem -Force -LiteralPath "$dir/data")) { throw "Refusing to package user data" }
New-Item -ItemType Directory -Force "$dir/data" | Out-Null
Copy-Item target/release/aria2c.exe,target/release/rclone.exe,README.md $dir
Copy-Item target/release/fluxdown.exe "$dir/S Download Manager.exe"
if (Test-Path target/release/WebView2Loader.dll) { Copy-Item target/release/WebView2Loader.dll $dir }
Copy-Item extension $dir -Recurse -Force
Copy-Item docs $dir -Recurse -Force
Copy-Item ui/Lucide-LICENSE.txt "$dir/licenses/"
Copy-Item target/engines/aria2c/*/COPYING "$dir/licenses/aria2.txt"
Copy-Item target/engines/aria2c/*/LICENSE.OpenSSL "$dir/licenses/"
Copy-Item target/engines/rclone/*/README.txt "$dir/licenses/rclone.txt"
$ffmpeg=Get-Item (Get-Command ffmpeg.exe).Source
Copy-Item $ffmpeg.FullName $dir
$license=Join-Path $ffmpeg.Directory.Parent.FullName 'LICENSE'
if(Test-Path $license){Copy-Item $license "$dir/licenses/ffmpeg.txt"}
Compress-Archive -Path $dir -DestinationPath target/SDownloadManager-win64.zip -Force -CompressionLevel Fastest
Get-FileHash target/SDownloadManager-win64.zip
