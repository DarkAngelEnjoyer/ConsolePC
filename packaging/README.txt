ConsolePC 0.2.0
===============

ConsolePC turns a Windows gaming PC into something closer to a console: a
full-screen game library you use with just a controller, plus a
controller-driven mouse and keyboard for the rest of Windows. It works the
same on the PC's own screen and on a TV through Apollo + Moonlight.


What you need
-------------
- Windows 10 or 11, 64-bit, on an administrator account (the account you
  play on).
- Steam and/or Ubisoft Connect, with games installed.
- A controller: PlayStation 5 / 4, Xbox, Switch Pro and most others work,
  over USB or Bluetooth (or forwarded by Moonlight).
- Microsoft Edge WebView2 Runtime and the Microsoft Visual C++
  Redistributable. Most PCs already have both; the installer checks.


Install
-------
1. Right-click the zip, choose Properties, tick "Unblock" (if it's there)
   and click OK.
2. Extract the zip to a folder.
3. Double-click Install.cmd and approve the Windows admin prompt.
4. Answer whether ConsolePC should open when you sign in.

Why admin rights: ConsolePC installs a small background service that reads
your controller. It needs admin rights so it can still work, and still close
games, when a game itself runs as admin. The ConsolePC screen and your games
run normally, without admin rights.

Windows SmartScreen may warn about it, because this build isn't signed by a
publisher. Choose "More info", then "Run anyway".


Set up Steam (important)
------------------------
Steam also listens to the PlayStation/Xbox button. In Steam, open
Settings > Controller and:

1. Turn OFF "Guide Button Focuses Steam".
2. Next to "Guide Button Chord Layout", choose Edit and remove the binding on
   Options / Start (by default it's Alt+Tab).

Leave Steam Input itself on. With an Xbox controller, also turn off Windows
Settings > Gaming > Xbox Game Bar > "Open Xbox Game Bar using this button on
a controller".


Controls
--------
PlayStation names first, Xbox in brackets.

Anywhere, any time
  PS (Xbox) button ................ Go to ConsolePC
  Hold PS + Options (Xbox + Menu)
    for about 2 seconds ........... Force-close the game you're playing.
                                    Unsaved progress is lost.
  PS + Create (Xbox + View) ....... Desktop mode on or off

In ConsolePC
  D-pad or left stick ............. Move
  L1 / R1 (LB / RB) ............... Jump 5 games left / right
  Cross (A) ....................... Play / select
  Circle (B) ...................... Back, or clear the search
  Triangle (Y) .................... Add / remove the game from favourites
                                    (favourites sit at the front)
  Options (Menu) .................. Settings
  Up from the games ............... Search. Cross (A) opens the keyboard.
  Down from the games ............. Desktop mode, Settings, Power
                                    (Sleep, Restart, Shut down)

While a game is running, press PS to come back. The game's tile shows
"Playing": select it to go back to the game, or choose "Quit game" below the
games.

Desktop mode (using Windows itself)
  Left stick ...................... Move the mouse (hold L2 / LT to go slow)
  Right stick ..................... Scroll
  Cross (A) ....................... Left click (hold to drag)
  Circle (B) ...................... Right click
  R3 (press the right stick) ...... Middle click
  Square (X) ...................... Escape
  Triangle (Y) .................... Keyboard on / off
  D-pad ........................... Arrow keys
  Options (Menu) .................. Enter
  Create (View) ................... Windows key (Start menu)
  L1 / R1 (LB / RB) ............... Back / Forward in a browser
  PS (Xbox) button ................ Back to ConsolePC

Desktop keyboard (Triangle in desktop mode)
  A bar along the bottom of the screen that types into whatever app is in
  front. It never takes focus, so it can't get stuck behind other windows.
  D-pad / left stick .............. Move between keys
  Cross (A) ....................... Type the key
  Circle (B) ...................... Delete
  Square (X) ...................... Space
  L1 / R1 (LB / RB) ............... Move the text cursor
  Options (Menu) .................. Enter
  Triangle (Y) .................... Close


Ubisoft Connect games
---------------------
Ubisoft games are found automatically. Ubisoft keeps no artwork on your PC,
so their tiles show the game's name until you add a free SteamGridDB API key
(steamgriddb.com > Preferences > API) in Settings.


Known issues
------------
- Some games with anti-cheat, or that run as admin, may not be followed once
  they start, and force-close may not work for them. Close them from the game.
- Windows admin prompts (UAC) can't be answered with a controller. That's a
  Windows security rule; use a mouse or keyboard for those.
- Background screenshots and some artwork need an internet connection.


Updates
-------
Settings > Check for updates compares your build with the newest one on
GitHub and installs it if there's a newer one. Windows asks for permission
once; approve it with a mouse (Windows doesn't accept a controller for that).
ConsolePC closes and reopens by itself, and keeps your settings.


Logs
----
Paste this into File Explorer's address bar:
    %LOCALAPPDATA%\ConsolePC
daemon.log is the current session; daemon.previous.log is the one before.


Uninstall
---------
Run Uninstall.cmd, either from the folder you extracted or from
C:\Program Files\ConsolePC. It asks whether to delete your settings too.
Settings are kept in %APPDATA%\com.consolepc.shell.
