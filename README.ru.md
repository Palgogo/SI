# SIGame для Linux и siq-pack

[English](README.md) · [Релизы](https://github.com/Palgogo/SI/releases) · [Лицензия MIT](LICENSE)

Независимый форк [VladimirKhil/SI](https://github.com/VladimirKhil/SI), адаптированный для ведения игры под Linux. В этом же репозитории находится отдельный Rust CLI для работы с SIQ и локальным редактором.

| Инструмент | Для чего | Первый Linux-релиз / установка |
| --- | --- | --- |
| **SIGame Linux** | Ведение игры офлайн со вторым экраном/проектором | [Предварительная версия 0.1.7](https://github.com/Palgogo/SI/releases/tag/linux-v0.1.7) |
| **siq-pack** (Rust CLI) | Проверка, сборка паков и редактирование открытых черновиков | [Первый стабильный CLI v2026.12.29.100](https://github.com/Palgogo/SI/releases/tag/siq-pack-v2026.12.29.100) · [Актуальная установка](rust/cli-packaging/README.md), Linux x86_64 |
| [**SIGameMaker**](https://github.com/Palgogo/SIGameMaker) | Редактор нескольких паков в браузере, совместная работа с CLI | Отдельный репозиторий · [Первый стабильный нативный релиз](https://github.com/Palgogo/SIGameMaker/releases/tag/v2026.12.29.100) · [Актуальная установка](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/feed/README.md) |

C# игра и Rust CLI выпускаются независимо. Подписанный пакетный репозиторий содержит CLI и Maker **не саму игру**.

## Играть

![Игровое поле SIGame для Linux](docs/linux/screenshots/board-table.png)

[Установка и руководство по Linux](docs/linux/README.ru.md) (Arch/portable). Подключите внешний экран перед запуском. Оставьте **Browser** в качестве экрана игрового поля. Откройте небольшой пак и проверьте вопросы и звук до начала игры.

В 0.1.7 исправлен NEXT на игровом поле без ожидания, сохранены пользовательские настройки таймеров. Это пока prerelease: виртуальный второй экран проверен, проектор и реальный звук нужно проверить физически. [Чеклист оборудования](https://github.com/Palgogo/SI/issues/5).

## CLI и редактор

[Подключение подписанного репозитория Arch/Omarchy или APT](https://github.com/Palgogo/SIGameMaker/blob/main/packaging/feed/README.md) · [установка, ручные пакеты и откат](rust/cli-packaging/README.md).

```bash
siq-pack --version
siq-pack --help
siq-pack inspect ./my-game.siq --json
siq-pack validate ./my-game.siq --json
siq-pack agent-help --json
```

Чтобы редактировать открытый пак через агента, запустите SIGameMaker и активируйте рабочее пространство. Нативный редактор использует **4180**, старый Docker/исходники — 4173.

```bash
siq-pack ws --url http://127.0.0.1:4180 list --json
siq-pack ws agent-help --json
siq-pack ws schema --json
```

[Руководство для агента](rust/docs/siq-pack-agent.md) · [Команды рабочего пространства](rust/docs/siq-pack-workspace.md). Preview изменений выполняется по умолчанию, запись требует `--execute`. Сохраняйте оригиналы, проверяйте ревизии и тестируйте экспорт в игре: успешная валидация архива не гарантирует воспроизведение всех сценариев и кодеков.

## Для разработки

[Справочник по C# проектам](README.development.md) · [Архитектура](ARCHITECTURE.md) · [Rust workspace](rust/README.md) · [План Linux](docs/linux/ROADMAP.md) · [История CLI](rust/cli-packaging/CHANGELOG.md).

Исходные приложения и формат SIQ разработаны Владимиром Хилем и участниками исходного проекта. Этот форк не является официальной сборкой upstream.
