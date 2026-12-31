# Device Hub

Українська | [English](README.en.md)

Одна програма для Windows 11, яка має замінити Razer Synapse, софт AULA, HeyMelody, Enco Widget та AutoHotkey-скрипт. Програма для особистого використання: без публікації, оновлень, телеметрії та облікових записів.

## Поточний стан

Етап 0 (середовище) готовий, наступний - етап 1 (діагностика, лише читання). Програма відкриває порожнє вікно, до пристроїв вона ще не звертається. Етапи та їхні умови завершення: [docs/PLAN.md](docs/PLAN.md).

## Пристрої

| Пристрій | З'єднання | Що заплановано |
|---|---|---|
| Миша Razer DeathAdder V2 X HyperSpeed | донгл 2.4 ГГц | заряд, DPI, частота, засинання, призначення кнопок |
| Навушники OPPO Enco Air2 Pro (модель ще підтвердити) | Bluetooth | підключення, заряд, шумозаглушення, еквалайзер, жести |
| Клавіатура AULA S75 Pro | кабель, частково донгл | підсвітка, бінди, макроси, екран, коліщатко |

Повний список: [docs/FUNCTIONS.md](docs/FUNCTIONS.md).

## Що потрібно для збірки

- Windows 11 x64 із WebView2
- Rust stable `x86_64-pc-windows-msvc` через rustup: версію, rustfmt і clippy задає `rust-toolchain.toml`
- Build Tools for Visual Studio 2022: компонент MSVC x64/x86 та Windows 11 SDK
- Node.js 22 LTS і npm
- Git
- uv - лише для допоміжних скриптів на Python 3.12

## Запуск

Команди виконувати в корені проєкту.

```powershell
npm install
```

```powershell
npm run tauri dev
```

Перша збірка довша, бо компілюються всі залежності. Інтерфейс у режимі розробки працює на `http://localhost:1420`, цей порт має бути вільним.

Готова програма без встановлювача:

```powershell
npm run tauri build
```

Результат: `target/release/device-hub.exe`.

## Перевірки

Перед кожним комітом мають проходити всі:

```powershell
cargo test --workspace
```

```powershell
cargo clippy --workspace --all-targets -- -D warnings
```

```powershell
cargo fmt --check
```

```powershell
npm run typecheck --workspace ui
```

```powershell
npm test --workspace ui
```

## Структура

| Шлях | Вміст |
|---|---|
| `crates/hub-core` | спільна модель: пристрій, стан, заряд, можливості, події, профілі |
| `crates/dev-razer`, `dev-oppo`, `dev-aula` | миша, навушники, клавіатура |
| `crates/hub-actions` | гарячі клавіші, коліщатко, скріншот, робочі столи |
| `crates/hub-cli` | діагностика з командного рядка |
| `app` | вікно Tauri, згодом трей і блок на панелі завдань |
| `ui` | інтерфейс: React, TypeScript, Tailwind CSS |
| `vendor` | запозичені джерела за зафіксованими комітами |
| `design` | HTML-макети інтерфейсу, обраний - `device-hub.html` |
| `docs` | функції, протоколи, план, дизайн, правила самостійної роботи |

Крейти, крім `hub-cli` та `app`, поки порожні.

## Безпека пристроїв

- Спочатку читання, потім запис. Перший запис кожного нового типу - лише за згодою власника.
- Прошивка, завантажувач, стирання та невідомі команди не використовуються.
- Пам'ять клавіатури зношується, тому запис у неї лише за явною дією власника і лише коли дані змінилися.

Усі правила: [CLAUDE.md](CLAUDE.md). Факти про протоколи: [docs/PROTOCOLS.md](docs/PROTOCOLS.md).

## Ліцензії

Запозичений код лежить у `vendor/` разом зі своїми ліцензіями (GPL, MIT, 0BSD). Перелік джерел і комітів: [vendor/README.md](vendor/README.md).
