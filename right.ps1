# Whether everything is right after whatever goes wrong.
$b = "$env:LOCALAPPDATA\ledger\ledgertrial.exe"; $env:WHERE = "$env:LOCALAPPDATA\ledger\run"
New-Item -ItemType Directory -Force $env:WHERE | Out-Null
$bad = 0
foreach ($c in 'who', 'kill ledger 100 200', 'each ledger 40', 'full ledger 20', 'fail ledger 20', 'many ledger 4 100', 'many ledger 4 60 1', 'many ledger 4 60 4', 'many ledger 8 60', 'mend 4 100', 'mend 4 40 1', 'stop ledger 40', 'left 4 3', 'left 6 2', 'damage 60 20') {
  "`n======== $(Get-Date -Format HH:mm:ss) $c"; & $b @($c -split ' '); if ($LASTEXITCODE) { $bad++; "ENDED WITH $LASTEXITCODE" }
}
"`n======== the same, and the system knows no locks"
$env:NO_LOCKS = '1'
foreach ($c in 'kill ledger 100 60', 'many ledger 4 40', 'mend 4 30') { "`n======== $(Get-Date -Format HH:mm:ss) $c"; & $b @($c -split ' '); if ($LASTEXITCODE) { $bad++; "ENDED WITH $LASTEXITCODE" } }
"`n$bad commands ended with an error"; exit $bad
