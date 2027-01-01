# HeartDeck for Geometry Dash

[English](#english) · [Русский](#русский)

## English

A small mod for [Geode](https://geode-sdk.org) that tells HeartDeck which level you play and how far you get. In the **History** you then see at which percent of a level your heart beats the fastest, and a mark for every death.

**You need:** Geometry Dash with [Geode](https://geode-sdk.org) on Windows or macOS, and HeartDeck on the same computer. The file depends on the version of the game, which Geode shows in its list of mods:

| Game | Geode | File |
| --- | --- | --- |
| 2.2091 | 6.1 or newer | `heartdeck-geometry-dash-2.2091.geode` |
| 2.2081 | 5.11.2 | `heartdeck-geometry-dash-2.2081.geode` |

1. Take the file for your version from the [HeartDeck downloads](https://github.com/soulsb/HeartDeck/releases/latest). Is it not there? Then it comes with the next version.
2. Open the folder of the game: in Steam right-click **Geometry Dash → Manage → Browse local files**. On a Mac also right-click the game there and choose **Show Package Contents → Contents**.
3. Put the file into **geode → mods** and restart the game. After an update of the game, replace it with the file for the new version.
4. Start HeartDeck, connect your sensor and play. After the first attempt *Settings* says "The mod is connected".

Everything stays on your computer. The mod changes nothing in the game. Practice mode and start positions count as practice: deaths are on the chart, but not in the numbers of the level. Platformer levels have no percents, so they only get attempts and marks.

To remove it, delete the file or use the list of mods in Geode.

## Русский

Маленький мод для [Geode](https://geode-sdk.org). Он говорит HeartDeck, какой уровень ты проходишь и до какого процента дошёл. В **«Истории»** появляется пульс по ходу уровня: видно, на каком проценте сердце бьётся сильнее всего, и каждая смерть отмечена на графике.

**Что нужно:** Geometry Dash с [Geode](https://geode-sdk.org) на Windows или macOS и HeartDeck на том же компьютере. Файл зависит от версии игры, её видно в списке модов Geode:

| Игра | Geode | Файл |
| --- | --- | --- |
| 2.2091 | 6.1 или новее | `heartdeck-geometry-dash-2.2091.geode` |
| 2.2081 | 5.11.2 | `heartdeck-geometry-dash-2.2081.geode` |

1. Возьми файл для своей версии на [странице загрузки HeartDeck](https://github.com/soulsb/HeartDeck/releases/latest). Его там нет? Значит, он выйдет со следующей версией.
2. Открой папку игры: в Steam правой кнопкой **Geometry Dash → Управление → Просмотреть локальные файлы**. На Mac ещё нажми на игру правой кнопкой и выбери **Показать содержимое пакета → Contents**.
3. Положи файл в папку **geode → mods** и перезапусти игру. Когда игра обновится, замени его файлом для новой версии.
4. Запусти HeartDeck, подключи датчик и играй. После первой попытки в «Настройках» появится «Мод подключён».

Всё остаётся на твоём компьютере. В самой игре мод ничего не меняет. Режим практики и старт с середины считаются тренировкой: смерти видны на графике, но в числа уровня не входят. У платформенных уровней нет процентов, поэтому для них есть только попытки и отметки.

Чтобы убрать мод, удали файл или открой список модов в Geode.

## Building

Set up the [Geode SDK](https://docs.geode-sdk.org/getting-started/) and run `geode build` in this folder. `mod.json` is for the newest version of the game; GitHub Actions puts the other versions into it. GitHub Actions builds it for both systems with every change. The format of the messages is in [docs/local-api.md](../../docs/local-api.md).
