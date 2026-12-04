@echo off
REM One-time setup on a Windows laptop. Needs Python 3.11+ from python.org ("Add python.exe to PATH" ticked).
python --version || (echo Install Python from https://www.python.org/downloads/ first & pause & exit /b 1)
python -m pip install --upgrade pip
python -m pip install -r "%~dp0requirements.txt"
python "%~dp0nisar_kit.py" -h
echo.
echo Setup done. Test:  python "%~dp0nisar_kit.py" info D:\nisar\YOUR_FILE.h5
pause
