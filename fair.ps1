# Who gets in next, when several programs write all the time: the way it is, and three ways of letting the others in. The first argument is only a heading.
$b = "$env:LOCALAPPDATA\ledger\ledgertrial.exe"; $env:WHERE = "$env:LOCALAPPDATA\ledger\run"
New-Item -ItemType Directory -Force $env:WHERE | Out-Null
function run { "`n======== scanner $($args[0]), FAIR=$($env:FAIR): $($args[1..9] -join ' ')"; & $b @($args[1..9]); if ($LASTEXITCODE) { "ENDED WITH $LASTEXITCODE" } }
foreach ($fair in '', 'polite', 'always', 'kernel') {
  $env:FAIR = $fair
  run $args[0] queue 8 0 15
  run $args[0] queue 4 0 15
  run $args[0] queue 1 0 8
  run $args[0] many ledger 4 30
}
exit 0
