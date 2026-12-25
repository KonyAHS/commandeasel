# Performance

How CommandEasel compares with [Command Palette](https://learn.microsoft.com/windows/powertoys/command-palette/overview) from Microsoft PowerToys. Lower is better everywhere.

| | CommandEasel 0.4.0 | Command Palette 0.13 |
| --- | ---: | ---: |
| **Memory in use** | | |
| After starting | 3.8 MB | 151 MB |
| While searching | 7.9 MB | 159 MB |
| 20 seconds after closing | 0.6 MB | 159 MB |
| **Memory reserved** | | |
| After starting | 5.7 MB | 276 MB |
| While searching | 11.7 MB | 285 MB |
| 20 seconds after closing | 9.4 MB | 285 MB |
| **Size** | | |
| Download | 0.18 MB | 72 MB |
| Installed | 0.39 MB | 179 MB |

"In use" is private memory that is in RAM, the number Task Manager shows. "Reserved" also counts memory that Windows has moved out of RAM.

## Speed

CommandEasel searches apps, settings, conversions and commands in about 0.25 ms per typed letter, and draws the window in about 1 ms. File results come from Everything and arrive a moment later.

Opening times are not compared here, because they were not measured in a way that is fair to both.

## How it was measured

- **PC:** Windows 11 26H2, Ryzen 7 9800X3D, December 2026.
- **Versions:** the released `commandeasel.exe` 0.4.0, and Command Palette 0.13.13096 as installed by PowerToys 0.102, with its dock turned off.
- **Steps:** start the app in the background, wait 9 seconds, open it, enter seven searches (`blu`, `bluetooth`, `27500`, `27500 yen`, `note`, `notepad`, `calc`), close it, and wait 20 seconds. A script put the searches into the search box.
- **Numbers:** the median of three rounds. The rounds differed by 2 MB at most.
- **Counted for Command Palette:** only its main process. Its PowerToys extension runs in a process of its own and used another 29 MB. The rest of PowerToys is left out.
- **Sizes:** Command Palette's own package. It normally comes with the PowerToys installer, which is about 300 MB and contains many other tools.

Command Palette also does things CommandEasel does not, such as installing extensions and showing a dock, so this compares what each one costs to keep running, not what each one can do.
