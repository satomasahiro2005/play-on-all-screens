@echo off
setlocal
set "NODE=%~dp0..\bin\node.exe"
if not exist "%NODE%" set "NODE=node.exe"
"%NODE%" "%~dp0mpv_bridge.js"
