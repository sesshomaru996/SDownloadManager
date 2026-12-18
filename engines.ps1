$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
New-Item -ItemType Directory -Force target/engines | Out-Null
function Install-FluxEngine($url,$sha,$exe){
  $zip="target/engines/$exe.zip"
  Invoke-WebRequest $url -OutFile $zip
  if((Get-FileHash $zip).Hash -ne $sha){throw "SHA256 mismatch: $exe"}
  Expand-Archive $zip "target/engines/$exe" -Force
  $binary = Get-ChildItem "target/engines/$exe" -Recurse -Filter "$exe.exe" | Select-Object -First 1
  foreach($mode in 'debug','release'){
    New-Item -ItemType Directory -Force "target/$mode" | Out-Null
    Copy-Item $binary.FullName "target/$mode/"
  }
}
Install-FluxEngine 'https://github.com/aria2/aria2/releases/download/release-1.37.0/aria2-1.37.0-win-64bit-build1.zip' '67D015301EEF0B612191212D564C5BB0A14B5B9C4796B76454276A4D28D9B288' aria2c
$v='v1.70.3'
$file="rclone-$v-windows-amd64.zip"
$base="https://downloads.rclone.org/$v"
$hashes=Invoke-RestMethod "$base/SHA256SUMS"
if($hashes -notmatch "(?m)^([0-9a-f]{64})\s+\*?$([regex]::Escape($file))\s*$"){throw 'Missing checksum'}
Install-FluxEngine "$base/$file" $Matches[1] rclone
