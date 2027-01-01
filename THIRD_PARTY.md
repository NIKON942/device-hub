# Запозичений код / Third-party code

Device Hub має ліцензію [GPL-3.0](LICENSE) (`GPL-3.0-only`). Усі ліцензії нижче з нею сумісні. Повні тексти лежать поруч із кодом у `vendor/<назва>`, точні коміти - у [vendor/README.md](vendor/README.md).

*Device Hub is licensed under [GPL-3.0](LICENSE) (`GPL-3.0-only`). All licences below are compatible with it. Their full texts are next to the code in `vendor/<name>`, the exact commits are in [vendor/README.md](vendor/README.md).*

## Код і дані в програмі / Code and data in the program

| Джерело / Source | Ліцензія / Licence | Що взято / What is used |
|---|---|---|
| [QuickBuds](https://github.com/spizganed/QuickBuds) | GPL-3.0-or-later | крейт `buds-core` без змін збирається в `crates/dev-oppo`<br>*the `buds-core` crate is built into `crates/dev-oppo` unmodified* |
| [AULA Toolkit](https://github.com/livvaa/AulaToolkit) | GPL-3.0-or-later | протокол клавіатури перенесено з TypeScript у Rust: `crates/dev-aula`; розташування клавіш `layouts/aula-s75-pro.json`; перелік і можливості ефектів та назви в `ui/src/effects.ts` і `locales`; еталонні байти для тестів<br>*keyboard protocol ported from TypeScript to Rust; key layout; the list, capabilities and names of effects; reference bytes for tests* |
| [OpenRazer](https://github.com/openrazer/openrazer) | GPL-2.0-or-later, тут за GPL-3.0 / *used under GPL-3.0* | команди миші та клавіатури Huntsman Mini в `crates/dev-razer`<br>*mouse and Huntsman Mini keyboard commands* |
| [openrazer-win](https://github.com/Ar4ikov/openrazer-win) | GPL-2.0-or-later, тут за GPL-3.0 / *used under GPL-3.0* | перелік команд Huntsman Mini, вибір колекції HID у Windows і місця клавіш у матриці: `crates/dev-razer`, `layouts/razer-huntsman-mini.json`<br>*the Huntsman Mini command list, choosing the HID collection in Windows and key positions in the matrix* |
| [Solaar](https://github.com/pwr-Solaar/Solaar) | GPL-2.0-or-later, тут за GPL-3.0 / *used under GPL-3.0* | факти про протокол HID++ та ID приймачів для `crates/dev-logi`, код свій<br>*facts about the HID++ protocol and receiver IDs, the code is our own* |
| [freenapse](https://github.com/MatthewSaintBull/freenapse) | MIT | формат призначення кнопок миші та приклади для тестів<br>*mouse button assignment format and test examples* |
| [open-rzr](https://github.com/aspidovss/open-rzr) | MIT | звірка команд миші<br>*cross-check of mouse commands* |
| [Aula_S75_Pro](https://github.com/osmanyalaz/Aula_S75_Pro) | MIT | напрями ефектів, запит моделі через донгл і факти про прошивку клавіатури<br>*effect directions, the model query over the dongle and keyboard firmware facts* |
| [aula-s75-pro-web-driver](https://github.com/tahmidxp96/aula-s75-pro-web-driver) | MIT OR 0BSD | порядок команд запису, вісім кольорів клавіатури<br>*write sequence, the keyboard's eight colours* |
| [Onest](https://github.com/googlefonts/onest) | OFL-1.1 | шрифт: `design/fonts`, `app/fonts`; ліцензія поруч<br>*typeface; the licence is next to the files* |

## Лише для довідки / Reference only

Лежать у `vendor/`, у програму не потрапляють. / *Kept in `vendor/`, not part of the program.*

| Джерело / Source | Ліцензія / Licence |
|---|---|
| [EncoDeck](https://github.com/TIANLI0/EncoDeck) | GPL-3.0-only |

У файлі `COPYRIGHT` Solaar сказано лише "version 2", а в заголовку кожного взятого файла - "version 2 of the License, or (at your option) any later version". Спираємося на заголовки.
*Solaar's `COPYRIGHT` file says only "version 2", while the header of every file used says "version 2 of the License, or (at your option) any later version". We rely on the headers.*

Спосіб розміщення блока на панелі завдань і перемикання звуку - з Enco Widget, власної програми автора Device Hub.
*The taskbar block placement and sound switching come from Enco Widget, the Device Hub author's own program.*

## Бібліотеки / Libraries

Версії зафіксовано в `Cargo.lock` і `package-lock.json`. / *Versions are pinned in `Cargo.lock` and `package-lock.json`.*

- **Rust:** `tauri`, `windows`, `hidapi`, `base64`, `minisign-verify`, `serde`, `serde_json`, `tiny-skia`, `ab_glyph` та їхні залежності / *and their dependencies*. Ліцензії / *Licences*: MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, MPL-2.0, Zlib, 0BSD, Unicode-3.0, Unlicense, CC0-1.0.
- **Вікно / Window:** `react`, `react-dom`, `scheduler`, `@tauri-apps/api` (MIT, Apache-2.0).
- **Лише для збірки й тестів / Build and test only:** MIT, Apache-2.0, ISC, BSD-2-Clause, BSD-3-Clause, 0BSD, MPL-2.0, BlueOak-1.0.0.

Повний перелік / *Full list*: `cargo metadata --format-version 1`, `npm ls --all`.

Назви Razer, OPPO, HeyMelody, AULA та Logitech належать їхнім власникам. Логотипів, зображень і прошивок цих компаній у репозиторії немає.
*Razer, OPPO, HeyMelody, AULA and Logitech are names of their respective owners. The repository contains none of their logos, images or firmware.*
