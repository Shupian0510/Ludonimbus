# How long, the same each time; the first argument is only a heading.
$b = "$env:LOCALAPPDATA\ledger\ledgertrial.exe"; $env:WHERE = "$env:LOCALAPPDATA\ledger\run"
New-Item -ItemType Directory -Force $env:WHERE | Out-Null
function run { "`n======== scanner $($args[0]): $($args[1..9] -join ' ')"; & $b @($args[1..9]); if ($LASTEXITCODE) { "ENDED WITH $LASTEXITCODE" } }
foreach ($round in 1..3) { foreach ($n in 100, 500) { run $args[0] time ledger $n } }
if ($args[1] -eq 'short') { exit 0 }
run $args[0] time files 500
run $args[0] queue 2 20 10
run $args[0] queue 4 0 10
run $args[0] queue 8 0 10
exit 0
