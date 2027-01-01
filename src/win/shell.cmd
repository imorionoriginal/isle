@echo off
rem Isle Terminal: the Command Prompt. Written by Isle on every start.
chcp 65001 >nul
set "ISLE_GREET=type "%ISLE_SHELL%\greeting.txt""
if "%ISLE_ROWS%"=="0" set "ISLE_GREET=rem"
doskey clear=cls $T %ISLE_GREET%
doskey celar=cls $T %ISLE_GREET%
doskey claer=cls $T %ISLE_GREET%
doskey ls=dir /w $*
doskey ll=dir $*
doskey cat=type $*
doskey which=where $*
doskey ai="%ISLE_AI%\python\python.exe" -X utf8 "%ISLE_AI%\ai.py" $*
%ISLE_GREET%
if not defined ISLE_RUN goto :eof
%ISLE_RUN%
