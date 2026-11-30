# UKeyAnimate

Лёгкий редактор перекладной (cutout) анимации для разработки игр. Rust + egui.

## Возможности (v0.1)

- **Иерархия частей**: перетащите слой на другой, чтобы привязать. Потомки следуют за родителем, мировая позиция при перепривязке сохраняется.
- **Анимация по ключам** с easing: Linear, Ease In, Ease Out, Ease In-Out, Step.
- **Эталон и состояния.** Эталон — базовая поза и спрайты. Состояние (idle, run, attack…) хранит только ключи и переопределения. Если заменить картинку в эталоне, она поменяется во всех состояниях, где её не переопределяли.
- Ключи хранятся как **смещения от эталона**, поэтому правка базовой позы не ломает анимации.
- **Onion skin**: предыдущие кадры показываются красным, следующие зелёным.
- **Экспорт**: спрайтшит PNG (сетка) + JSON (размер кадра, колонки, fps, origin). Можно также выгружать отдельные PNG кадров.
- Undo/Redo, сохранение проекта в `.ukey` (JSON, пути к PNG относительные).

## Управление

| Действие | Как |
|---|---|
| Двигать часть | ЛКМ-драг во вьюпорте |
| Вращать вокруг pivot | Shift + ЛКМ-драг (Ctrl — шаг 15°) |
| Камера | СКМ-драг или Пробел + ЛКМ, колесо — зум |
| Ключ на выбранную часть | `K` |
| Удалить ключ / часть | `Del` |
| Кадр назад/вперёд | `←` `→` |
| Воспроизведение | `Enter` |
| Onion skin | `O` |
| Отменить / Повторить | `Ctrl+Z` / `Ctrl+Shift+Z` |

В режиме состояния любая правка позы ставит ключ на текущий кадр (автоключ). Easing ключа меняется по ПКМ на ромбике в таймлайне или в инспекторе.

## Установка тестовой сборки (Flatpak)

Каждый push в `main` собирается и публикуется в Flatpak-репозиторий на GitHub Pages.

```sh
flatpak remote-add --user --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
flatpak remote-add --user --no-gpg-verify ukeyanimate https://ugeenalex.github.io/ukeyanimate/repo/
flatpak install --user ukeyanimate io.github.ugeenalex.ukeyanimate
flatpak run io.github.ugeenalex.ukeyanimate
```

Обновление: `flatpak update`.

Можно поставить и вручную: скачайте `ukeyanimate-x86_64.flatpak` из артефактов workflow (вкладка Actions) или из Releases, затем выполните `flatpak install --user ukeyanimate.flatpak`.

## Сборка из исходников

```sh
cargo run --release -p ukeyanimate
cargo test --workspace
cargo run -p ukey-core --example demo -- /tmp/demo   # демо-персонаж + экспорт
```

Локальная Flatpak-сборка:

```sh
flatpak-builder --user --install --force-clean --install-deps-from=flathub build-dir packaging/io.github.ugeenalex.ukeyanimate.yml
```

## Структура

```
crates/ukey-core     ядро без UI: модель, вычисление позы, история, проект, экспорт (с тестами)
crates/ukeyanimate   редактор на egui: вьюпорт, таймлайн, иерархия, инспектор
packaging/           Flatpak-манифест, .desktop, metainfo, иконка, MIME
```

## Формат экспорта

`<state>.png` — сетка кадров `columns × rows`, `<state>.json`:

```json
{ "state": "wave", "fps": 12, "looped": true, "frame_count": 12,
  "frame_width": 124, "frame_height": 198, "columns": 4, "rows": 3,
  "origin": [62.0, 140.0], "image": "wave.png" }
```

`origin` — положение мировой точки (0,0) внутри кадра. В Godot это `offset` для `Sprite2D`/`AnimatedSprite2D` (`hframes = columns`, `vframes = rows`).
