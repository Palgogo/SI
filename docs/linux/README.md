# SIGame for Linux

[По-русски](README.ru.md) · [Plans](ROADMAP.md) · [Downloads](https://github.com/Palgogo/SI/releases)

An unofficial Linux build of **SImulator**, the offline SIGame host app by [Vladimir Khil](https://github.com/VladimirKhil/SI).
The host controls the game on the laptop, and the players see the board on a second monitor or a projector. No internet is needed.

![Host window during a video question](screenshots/host-video.png)
![Board for the players](screenshots/board-table.png)

Players on phones, or a host who runs the game from a phone? Use the [web version](https://github.com/Palgogo/SIGame.SelfHost).

## Install on Arch Linux or Omarchy

Download `sigame-bin-*-x86_64.pkg.tar.zst` from [Releases](https://github.com/Palgogo/SI/releases), then run in the download folder:

```bash
sudo pacman -U sigame-bin-*-x86_64.pkg.tar.zst
```

Start **SIGame** from the app menu. To remove it: `sudo pacman -R sigame-bin`.

On other distributions, unpack `sigame-*-linux-x64.tar.gz` and run `SIGAME_LIB="$PWD" ./sigame` in the unpacked folder.
Chromium and `jq` are required. This way has not been tested.

## Host a game

1. Connect the projector **before** starting SIGame.
2. Choose a `.siq` pack, the number of players and the times, then press **START GAME**.
   Keep **Browser** as the board screen: in the other modes videos do not start and there may be no sound.
3. Click a price to open a question. **NEXT** moves on; after a question it may have to be pressed twice to show the answer.
   With 0 players the game is just questions: no points, secrets or stakes, and **NEXT** shows the answer at once.
   At the table **NEXT** immediately selects a random remaining question. Pressing **NEXT** during the round-theme
   introduction or to finish the previous question also selects the next question without another click.
   *Random question after* in the time settings defaults to 3 seconds; the 2 and 3 presets are available both
   before and during the game. The countdown starts only once the table accepts a choice, not during the
   question or answer. Moving the mouse over the question table restarts the delay, a manual choice cancels
   it, and **NEXT** chooses immediately. **Pause game** stops the clock, 0 disables automatic selection.
   Existing saved settings (including 30 seconds) are kept; select 2 or 3 to change an older profile.
4. For multiple-choice questions, in a game without players click the answer on the host screen:
   a wrong choice turns red; a correct choice turns green and reveals the authored answer (including media).
   **NEXT** can reveal an unanswered question. With players, choose the named option and press **+** or **−**
   next to the answering player to give or take points. The correct choice is highlighted when the answer is revealed.
   Exactly four choices stay in a compact right-hand column, leaving the large left area for the image or video, without cropping.
   The host sees the complete option text and the full correct answer, local image thumbnails, and controls for media playback on the board.
   In offline games with 0 players, both question comment fields are shown only to the host while the question is open; they do not add another NEXT screen.
5. In the final, click themes to remove them until one is left. **NEXT** or the same countdown removes a random one.

| During the game | |
|---|---|
| Previous / Next round | Jump between rounds at any time |
| +5 min to round | More time for the round, even when it has just run out |
| +10 s to answer | More time for the timer that is running now |
| Timers | Times for the next questions |
| Sound | Board volume up to 300% for quiet videos, sound test: left speaker, right speaker, music |
| Space or → | NEXT only, even after clicking a round button; hold does not repeat |
| Bottom bar | Pause and rewind video or music |

## Changes compared with upstream

- New host window: large buttons, all settings on one page, sizes that follow the screen scale.
- Pause and rewind for video and music, round buttons, time that can be changed during the game.
- Ending a game while a large video is loading takes about 1.5 s instead of 20-30 s.
- App menu entry, icon, `.siq` file type, Arch package.

Based on upstream commit `b5a50fb7`.

## Known limits

- Tested on one laptop with Omarchy (Hyprland). Phones as buttons and a real projector have not been tested.
- The board is placed on the second monitor automatically only on Hyprland. Checked with a virtual second screen.
  Elsewhere, move the board window yourself and press F11.
- A change of the screen scale needs a restart of the app.

## Build

With the .NET 10 SDK: `deploy/linux/build-archive.sh`, then `makepkg -f` in `deploy/linux`.
A pushed tag `linux-v<version>` builds both files on GitHub and publishes a release.
Tests: `dotnet test test/SImulator/SImulator.ViewModel.Tests/SImulator.ViewModel.Tests.csproj`, and the same for `test/Common/SIPackages.Tests`, `SIEngine.Core.Tests` and `SIEngine.Tests`. GitHub runs all four on every push to `linux`.

All screenshots are in [`screenshots`](screenshots). They use a demo pack made for this page.
