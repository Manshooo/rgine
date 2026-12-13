# rgine

rgine — модульный 3D-движок на Rust для Windows, Linux, macOS и Android.
Игру можно запустить из редактора, собрать через CLI или проверить без окна и GPU.
Для 2D доступны экранные интерфейсы, меню и сенсорное управление.

Завершены этапы MVP 0–7 и первые четыре этапа разработки движка для
[Arcanists](https://github.com/Manshooo/arcanists). В [Windows-сборке с двумя колониями](docs/adr/0053-orbital-transitions.md#packaged-acceptance-run)
проверены перелёт между планетами, работа дальней колонии и восстановление
игры из сохранения. В [ближайших планах](docs/ROADMAP.md#scenes-and-presentation)
иерархия трансформаций в ECS, обновление связанных префабов в запущенной
игре и создание коллайдеров для примитивов в редакторе.

[Состояние проекта](PROJECT_STATUS.md) · [План разработки](docs/ROADMAP.md#engine-development-after-01) · [Вехи на GitHub](https://github.com/Manshooo/rgine/milestones) · [История изменений](CHANGELOG.md)

## Быстрый старт

### Из исходников

Установите [Rust и Cargo через rustup](https://rustup.rs/). Репозиторий использует
канал `stable`. Для Windows с MSVC установите Visual Studio Build Tools с набором
**Desktop development with C++**, компонентами **MSVC x64/x86 build tools** и
**Windows SDK**. [Настройка MSVC для Rust](https://rust-lang.github.io/rustup/devel/installation/windows-msvc.html).

Из корня репозитория запустите готовый [3D-платформер](templates/platformer-3d/README.md).

```sh
cargo run --locked -p platformer-3d
```

**A/D** или стрелки двигают персонажа, **Пробел** отвечает за прыжок, **Esc**
открывает паузу. Соберите четыре монеты и коснитесь фиолетового чекпоинта.
После падения персонаж вернётся к нему с собранными монетами.

### Из Windows x64 SDK

Если у вас есть [архив SDK из сборки-кандидата](docs/phase-7-windows-candidate.md),
распакуйте его и откройте `bin/engine-launcher.exe`. Выберите **New project → 3D Platformer**,
укажите новую папку за пределами SDK и нажмите **Play** в редакторе.
Лаунчер и редактор входят в архив. Для сборки и упаковки игры нужны Rust, Cargo
и инструменты MSVC. [Работа с установленным SDK](apps/launcher/README.md#use-an-installed-sdk).

## Создание проекта из исходников

Соберите [редактор](apps/editor/README.md) вместе с [лаунчером](apps/launcher/README.md)
и выберите шаблон **Empty Project** или **3D Platformer**. Лаунчер запомнит
каталог проекта и откроет его `project.ron` в редакторе.

```sh
cargo build --locked -p engine-launcher -p engine-editor
cargo run --locked -p engine-launcher -- new --engine .
```

Через CLI можно создать проект в соседней папке `my-platformer` и сразу запустить его.

```sh
cargo run --locked -p engine-cli -- new platformer-3d ../my-platformer --engine .
cd ../my-platformer
cargo run
```

Параметр `--engine .` привязывает проект к текущей рабочей копии rgine.
Первый запуск создаёт собственный `Cargo.lock`. Для пустой сцены замените
`platformer-3d` на `empty` и откройте созданный `project.ron` в редакторе.

## Возможности движка

- **Симуляция.** Собственная архетипная ECS, фиксированный шаг, игровые часы,
  запись и воспроизведение ввода, физика Rapier и интерполяция движения.
- **Графика.** PBR на `wgpu`, граф рендеринга, инстансинг, отражения от окружения,
  анимация отдельных частей glTF-моделей и смена планов камеры.
- **Сцены и ресурсы.** Идентификаторы GUID, сцены и префабы в RON, миграции,
  компиляция сцен для игры и обновление ресурсов во время разработки.
- **Интерфейс и звук.** [Разметка XML](docs/game-ui-layout.md),
  [стили CSS](docs/game-ui-styles.md), действия ввода и звук через Kira.
- **Миры и сохранения.** Подвижные системы отсчёта, [планетарные сетки и навигация](docs/adr/0052-planet-surfaces.md),
  [фоновая симуляция регионов и сохранение состояния](docs/adr/0051-region-simulation-and-checkpoints.md).
- **Инструменты.** Иерархия сцены, инспектор, манипуляторы, отмена и повтор операций,
  запуск игры отдельным процессом, [профилировщик кадров](docs/frame-profiler.md)
  и [упаковка игры](docs/phase-6-package-verification.md).

## Примеры и проверки

Следующие команды выполняются из корня rgine.

```sh
cargo run --locked -p engine-app --example procedural_scene
```

Стрелки вращают камеру, **W/S** меняют расстояние, **Пробел** добавляет или
убирает куб. Добавьте `-- --reflections` в конец команды, чтобы сравнить
отражения на гладких и шероховатых поверхностях.

Для проверки окна без сцены используйте пример `empty_window`, для проверки
вывода кадра через `wgpu` — `clear_window`.

```sh
cargo test --locked -p engine-app --test input_replay
cargo test --locked -p orbital-fixture
```

Первая команда проверяет воспроизведение записанного ввода и итоговое состояние ECS.
Вторая запускает тесты анимации, камеры, паузы и восстановления двух колоний без окна.
[Сборка и тестирование всего проекта](docs/CONTRIBUTING.md#before-submitting-changes) · [Архитектура](docs/ARCHITECTURE.md).

## Текстуры KTX2 для glTF

Пример применяет KTX2 как карту базового цвета ко всем примитивам статической
glTF-модели. Модель предоставляет координаты `TEXCOORD_0` и множители цвета.

```sh
cargo run --locked -p engine-app --example gltf_prop -- crates/asset/tests/fixtures/textured-quad.gltf crates/asset/tests/fixtures/mip-colors.ktx2
```

Поддерживаются обычные 2D-текстуры `VK_FORMAT_R8G8B8A8_UNORM` и
`VK_FORMAT_R8G8B8A8_SRGB` с явно записанными mip-уровнями, прямой альфой
и ориентацией от верхнего левого угла. Загрузчик сохраняет размеры и все
записанные mip-уровни. Рендерер учитывает цветовое пространство при выборке.
Файл передаётся отдельно от модели. Basis Universal, блочное сжатие,
суперсжатие, массивы и кубические текстуры не поддерживаются.
Диагностика загрузки указывает путь к исходному файлу.
[Спецификация KTX 2.0](https://registry.khronos.org/KTX/specs/2.0/ktxspec.v2.html).

## Выбор графического API

На Windows движок сначала пробует DX12, на macOS — Metal, на Linux и Android — Vulkan. При ошибке инициализации он пробует следующий доступный API.

Для диагностики можно ограничить автоматический выбор переменной `WGPU_BACKEND`. В PowerShell можно явно выбрать DX12 для текущего запуска.

```powershell
$env:WGPU_BACKEND = 'dx12'
cargo run --locked -p engine-app --example clear_window
Remove-Item Env:WGPU_BACKEND
```

Переменная `RUST_LOG=engine_render=info` включает сообщения о неудачных попытках и выбранном GPU-бэкенде в примерах приложения.

На совместимом адаптере движок выбирает bindless и записывает режим в тот же лог. Чтобы сравнить изображение процедурной сцены в режиме classic, запустите пример с `RGINE_FORCE_CLASSIC=1`. На адаптере без нужных возможностей движок автоматически использует classic.

```powershell
$env:RGINE_FORCE_CLASSIC = '1'
cargo run --locked -p engine-app --example procedural_scene
Remove-Item Env:RGINE_FORCE_CLASSIC
```

## Лицензия

Можно выбрать одну из двух лицензий.

- Apache License 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT ([LICENSE-MIT](LICENSE-MIT)).

`SPDX: MIT OR Apache-2.0`. Вклад в проект принимается на тех же условиях, без отдельного соглашения.
