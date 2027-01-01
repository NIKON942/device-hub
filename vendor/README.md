# Запозичені джерела

Лише потрібні файли, без змін, зі збереженим розташуванням. Завантажено 2026-12-31 за вказаними комітами. Оновлювати тільки свідомо, разом із хешем у цій таблиці.

| Папка | Джерело | Коміт | Ліцензія | Навіщо |
|---|---|---|---|---|
| `openrazer` | https://github.com/openrazer/openrazer | `d2ef6275b0a4b8accc30df10993dd0c2ed7f26dd` | GPL-2.0-or-later | еталон команд миші та Huntsman Mini |
| `open-rzr` | https://github.com/aspidovss/open-rzr | `4809be6552f3cb201815d4c36863c0bcf8742965` | MIT | крейти `rzr-*` для `dev-razer` |
| `freenapse` | https://github.com/MatthewSaintBull/freenapse | `295771690dba4a7ab078297b9306d871a56f403c` | MIT | призначення кнопок миші |
| `openrazer-win` | https://github.com/Ar4ikov/openrazer-win | `f92f4b1b94fce3060997aab53d7791ee455455e1` | GPL-2.0-or-later | доступ до миші й Huntsman Mini у Windows, команди та матриця Huntsman Mini |
| `QuickBuds` | https://github.com/spizganed/QuickBuds | `55cf5122086af59b6edc53b8bb29be1e088d6a5e` | GPL-3.0-or-later | `buds-core` для `dev-oppo`, оболонка Windows |
| `EncoDeck` | https://github.com/TIANLI0/EncoDeck | `42fdf8d7207b7dfb2da4dca79327dbb5ffe02cbe` | GPL-3.0-only | звірка протоколу OPPO, RFCOMM |
| `AulaToolkit` | https://github.com/livvaa/AulaToolkit | `46229af6c8aa645fd89e1553a2c5eff4538c3090` | GPL-3.0-or-later | протокол клавіатури для `dev-aula` |
| `aula-s75-pro-web-driver` | https://github.com/tahmidxp96/aula-s75-pro-web-driver | `9b82f963bc097e0ef90126bbc9770bcb50026075` | MIT або 0BSD | кольори, екран, анімації, довідка Fn |
| `Aula_S75_Pro` | https://github.com/osmanyalaz/Aula_S75_Pro | `358564909f88f2085b2c2d50dc429f170f3f910e` | MIT | опис протоколу та розбір прошивки |
| `solaar` | https://github.com/pwr-Solaar/Solaar | `e7304c4c451cc9bb4f206a914844525e67856a28` | GPL-2.0-or-later | опис HID++ для `dev-logi` |

Тексти ліцензій лежать у кожній папці.

- Папка не входить до workspace. Збирається з неї лише `QuickBuds/core` (`buds-core`) як залежність `dev-oppo`.
- Заводську анімацію AULA та зображення не копійовано: на них ці ліцензії не поширюються.
- Проєкти без ліцензії (перелік у `CLAUDE.md`) сюди не класти.
