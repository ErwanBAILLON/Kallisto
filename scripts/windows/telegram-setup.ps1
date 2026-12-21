# Sets up the Telegram bot for Kallisto. Run it yourself: the token is typed
# here, hidden, and stored only as a user environment variable. Nobody else sees it.
#   powershell -ExecutionPolicy Bypass -File scripts\windows\telegram-setup.ps1
$ErrorActionPreference = 'Stop'
Write-Host "1. In Telegram, talk to @BotFather, send /newbot, and copy the token (a DEDICATED bot)."
$secure = Read-Host 'Token' -AsSecureString
$token = [Runtime.InteropServices.Marshal]::PtrToStringAuto([Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure))
try {
  $me = Invoke-RestMethod "https://api.telegram.org/bot$token/getMe"
} catch {
  Write-Host 'Telegram refused this token. Nothing was saved.'; exit 1
}
Write-Host ("Token OK: bot @{0}" -f $me.result.username)
Write-Host "2. Open the bot in Telegram and send it any message (for example: bonjour), then press Enter here."
[void](Read-Host)
$u = Invoke-RestMethod "https://api.telegram.org/bot$token/getUpdates"
$chats = @($u.result | ForEach-Object { $_.message.chat } | Where-Object { $_ -and $_.type -eq 'private' } | Sort-Object id -Unique)
if ($chats.Count -eq 0) { Write-Host 'No private message received. Nothing was saved.'; exit 1 }
if ($chats.Count -gt 1) {
  Write-Host 'Several people wrote to this bot:'
  $chats | ForEach-Object { Write-Host ("  {0}  {1}" -f $_.id, $_.first_name) }
  $chat = [int64](Read-Host 'Chat id to authorise (yours)')
} else { $chat = $chats[0].id; Write-Host ("Chat found: {0} ({1})" -f $chat, $chats[0].first_name) }
[Environment]::SetEnvironmentVariable('KALLISTO_TELEGRAM_TOKEN', $token, 'User')
[Environment]::SetEnvironmentVariable('KALLISTO_TELEGRAM_CHAT', "$chat", 'User')
Write-Host 'Saved. Restart Kallisto (stop.ps1 then start.ps1): she will log "Telegram connected as @..." and answer /status.'
