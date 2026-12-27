# Makes the key that signs the Android app. Run it once and keep the file and its password safe:
# without them nobody who has the app can update it. Neither belongs in the repo.
$ErrorActionPreference = 'Stop'
$java = if ($env:JAVA_HOME) { $env:JAVA_HOME } else { "$env:USERPROFILE\Android\jdk" }
$key = "$env:USERPROFILE\rusty-player.jks"
if (Test-Path $key) { throw "$key is already there. Using a new key would stop updates for everyone." }
& "$java\bin\keytool.exe" -genkeypair -keystore $key -alias rusty-player -keyalg RSA -keysize 4096 -validity 10000 -dname 'CN=Rusty Player'
if ($LASTEXITCODE) { exit $LASTEXITCODE }
[Convert]::ToBase64String([IO.File]::ReadAllBytes($key)) | Set-Clipboard
"Saved $key"
$page = 'https://github.com/ElkkuTee/rusty-player/settings/secrets/actions/new'
"Its text form is on the clipboard. Add these two secrets on the page that opens now:"
"  1. Name: ANDROID_KEYSTORE           Secret: paste the clipboard"
"  2. Name: ANDROID_KEYSTORE_PASSWORD  Secret: the password you just chose"
"Then keep a copy of $key and the password somewhere safe, like a USB stick."
Start-Process $page
"The second secret goes on the same page: $page"
