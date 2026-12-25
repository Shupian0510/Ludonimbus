# The same measurements each time; the first argument is only a heading.
$dir = "$env:LOCALAPPDATA\dbtrial"
$env:WHERE = $dir
function heading($t) { "`n======== scanner $($args[0]): $t" }
heading "every way as a whole" $args[0]
& "$dir\locktime.exe" $dir 500
heading "each step, the lock held for a while" $args[0]
& "$dir\locktime.exe" wait $dir 60
foreach ($n in 100, 500) {
  heading "database, $n games, no lock file (SQLite's own locks only)" $args[0]
  $env:LOCKS = 'either'; & "$dir\dbtrial.exe" time db-truncate $n; Remove-Item Env:LOCKS
  heading "database, $n games, lock file closed and read again" $args[0]
  & "$dir\dbtrial.exe" time db-truncate $n
  heading "database, $n games, lock file kept open, removed through the handle" $args[0]
  $env:KEEP = '1'; & "$dir\dbtrial.exe" time db-truncate $n; Remove-Item Env:KEEP
}
exit 0
