on run argv
set p to item 1 of argv
set n to item 2 of argv
with timeout of 90 seconds
tell application "Microsoft Excel"
if exists workbook n then error "already open"
do shell script "/usr/bin/open -g -a \"Microsoft Excel\" " & quoted form of p
repeat 60 times
if exists workbook n then exit repeat
delay 1
end repeat
if not (exists workbook n) then error "workbook not found"
set w to workbook n
if (full name of w as text) is not p then error "wrong path"
set sh to worksheet "Data" of w
if item 3 of argv is "oracle" then
calculate sh
set saved of w to false
save w
else
set z to value of range "B3" of sh
log z
end if
close w saving no
return version
end tell
end timeout
end run
