@echo off
rem Everything the trial has to show on a real Windows (ticket 360), one after the other: jobs.cmd [quick]
rem Nothing has to be built or installed. About 40 minutes; quick: two, to see whether it runs.
rem It works in %LOCALAPPDATA%\ledgertrial, a folder of its own on the disk where the program keeps its data, and removes it at the end.
rem The results go to the folder "results" beside this file, one text file for each command, and what matters to the end of the screen.
setlocal enabledelayedexpansion
cd /d "%~dp0"
set "B=%~dp0bin\ledgertrial-windows-x64.exe"
if not exist "%B%" echo bin\ledgertrial-windows-x64.exe isn't there & exit /b 1
if "%WHERE%"=="" set "WHERE=%LOCALAPPDATA%\ledgertrial"
if not exist "%WHERE%" mkdir "%WHERE%"
if not exist results mkdir results
ver > results\machine.txt
powershell -NoProfile -Command "Get-CimInstance Win32_Processor | Select-Object -ExpandProperty Name; Get-PhysicalDisk | Select-Object MediaType, BusType | Format-Table -HideTableHeaders; Get-MpComputerStatus | Select-Object AMRunningMode, RealTimeProtectionEnabled | Format-List" >> results\machine.txt 2>&1
"%B%" >> results\machine.txt 2>&1
if "%~1"=="quick" goto quick
call :one who
rem How long: nothing else should run meanwhile.
for %%r in (1 2 3) do for %%g in (100 500) do (
  set ROUND=%%r-
  call :one time ledger %%g
)
set ROUND=
call :one time files 500
for %%c in ("2 20 20" "4 0 20" "8 0 20") do call :one queue %%~c
rem Whether all is right after whatever goes wrong.
for %%c in ("kill ledger 100 300" "each ledger 40" "full ledger 20" "fail ledger 20" "many ledger 4 200" "many ledger 4 100 1" "many ledger 4 100 4" "many ledger 8 100" "mend 4 100" "mend 4 60 1" "mend 8 40" "stop ledger 40" "left 4 2" "left 6 1" "damage 100 20") do call :one %%~c
set NO_LOCKS=1
set ROUND=no-locks-
for %%c in ("kill ledger 100 60" "many ledger 4 60" "mend 4 40") do call :one %%~c
set NO_LOCKS=
goto told

:quick
set EVERY=25
for %%c in (who "kill ledger 20 5" "each ledger 10" "full ledger 10" "fail ledger 10" "many ledger 4 10 1" "mend 4 4 1" "stop ledger 10" "damage 10 1" "queue 2 20 2" "time ledger 20") do call :one %%~c

:told
rmdir /s /q "%WHERE%"
echo.
echo == ended with an error (nothing should stand here):
for %%f in (results\*.txt) do if /i not "%%~nxf"=="machine.txt" findstr /c:"ended with 0" "%%f" >nul || echo %%f
echo == wrong (nothing should stand here):
findstr /r /c:"disagree [1-9]" /c:"unreadable [1-9]" /c:"done and gone [1-9]" /c:"somebody else's [1-9]" /c:"errors [1-9]" /c:"errors [0-9]* and [1-9]" /c:"ended by itself" /c:"wrong or failed: [1-9]" /c:"two in at once [1-9]" /c:"not in at all [1-9]" results\*.txt
echo == before a game starts, in ms, the limit is 5 (only that game is picked out of the old files, how the program will do it):
findstr /c:"with only this game" results\*.txt
echo == the same with the old files read whole, only to compare:
findstr /c:"BEFORE A GAME" results\*.txt
echo == how long one waits for the others:
findstr /c:"programs, each writes" results\*.txt
echo all done: give back the folder results
exit /b 0

:one
set "name=%ROUND%%*"
set "name=!name: =-!"
echo %time:~0,8%  %*
"%B%" %* > "results\!name!.txt" 2>&1
echo ended with !errorlevel!>> "results\!name!.txt"
exit /b 0
