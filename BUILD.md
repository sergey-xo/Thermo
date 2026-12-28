# Сборка Thermo 1.0.1

Запускайте команды из корня проекта, где лежат `Cargo.toml`, `build.rs` и `build.cmd`. Сохраните скрытую папку `.cargo`. Файл `.cargo/config.toml` направляет Cargo к локальным зависимостям в `vendor`. Когда инструменты установлены, сборка работает без доступа к сети.

## Windows 10 и 11 x64

Для сборки нужны следующие инструменты.

- Rust с Cargo и целью `x86_64-pc-windows-msvc`. Базовая версия для этого комплекта — 1.90.0.
- Visual Studio Build Tools с компонентами «Разработка классических приложений на C++», MSVC x64/x86 и Windows SDK.
- .NET Framework 4.7.2 или более поздняя версия ветки 4.x с компилятором `Framework64\v4.0.30319\csc.exe`.

Закройте запущенный экземпляр через **Выход** в контекстном меню. Открытые исполняемые файлы могут помешать обновлению.

### Запуск из PowerShell или RustRover

В RustRover откройте папку Thermo и подключите только корневой `Cargo.toml`. Манифесты в `vendor` относятся к зависимостям. В терминале IDE можно выполнить те же команды, что в PowerShell.

```powershell
cargo test --frozen
.\run.cmd
```

Скрипт `run.cmd` собирает приложение с целью `x86_64-pc-windows-msvc` и запускает `target\x86_64-pc-windows-msvc\release\Thermo.exe` через PowerShell с `-Verb RunAs`. Для этого достаточно обычного терминала. Запускать RustRover или Cargo с повышенными правами не требуется.

Для ручной сборки и запуска из PowerShell со стандартными настройками Cargo выполните

```powershell
cargo build --release --frozen
if ($LASTEXITCODE -eq 0) { Start-Process -FilePath '.\target\release\Thermo.exe' -Verb RunAs }
```

Сборка под Windows создаёт `Thermo.exe` и каталог `sensors` рядом с ним. В этом каталоге находятся `Probe.exe`, конфигурация .NET и библиотеки. В обычной конфигурации Cargo без явной цели каталог результата — `target\release`.

Для проверки без оборудования выполните `.\run.cmd --demo`. Для проверки графа размытия в интерактивном сеансе Windows с работающей композицией выполните `cargo test --frozen windows_blur_graph -- --ignored`.

### Права при запуске

В `assets/thermo.manifest` заданы `requireAdministrator` и `uiAccess="false"`. Для MSVC без доступного `rc.exe` используется ресурс `assets/thermo.res` с тем же манифестом. Скрипт сборки проверяет его соответствие исходному XML. Ресурс встраивается в Thermo.exe и в отладочной, и в релизной сборке. Модульные тесты собраны отдельно, чтобы их запуск не требовал повышения прав.

При изменении манифеста обновите резервный ресурс из командной строки разработчика Windows SDK и контрольные суммы в `licenses/resources.sha256`. Команда обновления ресурса из корня проекта

```powershell
rc.exe /nologo /fo assets/thermo.res assets/thermo.rc
```

### Подготовка архива для пользователей

1. Если в `dist\Thermo` осталась предыдущая версия, перенесите её в другую папку. Так в новый выпуск не попадут старые DLL или журналы.
2. Запустите `.\build.cmd` из PowerShell или командной строки разработчика Visual Studio x64. Скрипт запускает тесты, собирает релиз для MSVC, проверяет `Probe.exe --check` и копирует комплект в `dist\Thermo`.
3. Убедитесь, что в комплекте есть `Thermo.exe`, папки `sensors` и `licenses`, документы `README.txt`, `LICENSE` и `THIRD_PARTY_NOTICES.md`. Упакуйте папку целиком. Архивы в `licenses\sources` тоже входят в поставку.

При наличии Python 3.11 или новее можно проверить комплект перед упаковкой. Дополнительные пакеты Python не нужны.

```powershell
python .\tools\check_licenses.py --dist .\dist\Thermo
Compress-Archive -Path .\dist\Thermo -DestinationPath .\dist\Thermo-1.0.1-Windows-x64.zip
```

### Диагностика

| Сообщение или симптом | Что проверить |
|---|---|
| `os error 740` при `cargo run` или запуске из IDE | Откройте терминал в корне проекта и выполните `.\run.cmd`. Либо соберите через `cargo build` и запустите EXE двойным щелчком |
| Cargo не находит Cargo.toml | Убедитесь, что PowerShell открыт в папке проекта. Команда `Test-Path .\Cargo.toml` должна вернуть `True` |
| `link.exe not found` | Установите средства сборки MSVC и SDK, затем откройте новый терминал разработчика x64 |
| `rc.exe not found. Using bundled assets/thermo.res` | Сборка MSVC использовала готовые ресурсы. Если значок или манифест менялись, пересоберите ресурсы из окружения с `rc.exe` |
| Ошибка компиляции C# | Откройте `probe-compiler.log` в папке профиля Cargo. Проверьте путь к `csc.exe` и наличие `bridge\lib\LibreHardwareMonitorLib.dll` |
| Сборка прошла, но нет показаний | Закройте Thermo и из папки с приложением запустите `.\sensors\Probe.exe --check`, затем `.\sensors\Probe.exe --once` |

При необходимости переменная `THERMO_CSC` задаёт путь к компилятору. Переменная `THERMO_PROBE_EXE` принимает абсолютный путь к заранее собранному адаптеру. Для штатной сборки оставьте обе переменные незаданными.

## Linux → Windows x64

Проверенная конфигурация для кросс-сборки включает Rust 1.90.0 с целью `x86_64-pc-windows-gnu`, MinGW-w64, Mono и эталонные сборки [Microsoft.NETFramework.ReferenceAssemblies.net472 1.0.3](https://www.nuget.org/packages/Microsoft.NETFramework.ReferenceAssemblies.net472/1.0.3). В переменной `FX` укажите распакованный каталог `build/.NETFramework/v4.7.2` из пакета. В PATH нужны `mcs`, `mono`, `x86_64-w64-mingw32-gcc` и `x86_64-w64-mingw32-windres`.

```bash
set -eu
cargo test --frozen
mkdir -p target/probe
mcs -noconfig -nostdlib -platform:x64 -optimize+ \
    -r:"$FX/mscorlib.dll" -r:"$FX/System.dll" -r:"$FX/System.Core.dll" \
    -r:"$FX/System.Management.dll" -r:bridge/lib/LibreHardwareMonitorLib.dll \
    -out:target/probe/Probe.exe bridge/Probe.cs
export THERMO_PROBE_EXE="$PWD/target/probe/Probe.exe"
cargo build --frozen --release --target x86_64-pc-windows-gnu
BIN=target/x86_64-pc-windows-gnu/release
mono "$BIN/sensors/Probe.exe" --check
mkdir -p dist/Thermo
cp "$BIN/Thermo.exe" README.txt LICENSE THIRD_PARTY_NOTICES.md dist/Thermo/
cp -R "$BIN/sensors" licenses dist/Thermo/
python3 tools/check_licenses.py --dist dist/Thermo
```

При кросс-сборке без заданного адаптера или компилятора Cargo может создать только интерфейс. Настоящий опрос датчиков и работу эффектов проверяйте на Windows. Обычная команда `cargo run --frozen` на Linux создаёт PNG с демонстрационными показаниями.

## Лицензии и обновления

- `python tools/check_licenses.py` сверяет Cargo.lock, контрольные суммы файлов vendor, перечень DLL, ресурсы, исходники модулей и локальные ссылки в документации. Сетевая проверка лицензий в скрипт не входит.
- После изменения Rust-зависимостей проверьте условия новых пакетов. Для пересоздания `licenses/rust.json` и `licenses/Rust-dependencies.txt` используйте `python tools/check_licenses.py --write-rust`. Проверьте также упоминания версий и количества пакетов в документации.
- Для новых DLL, шрифтов и модулей заново проверьте исходные проекты, тексты лицензий, вложенные компоненты, ссылки на точные ревизии и хеши. Обновите [указатель](THIRD_PARTY_NOTICES.md), `licenses/dotnet.json`, `licenses/resources.sha256` и исходники в `licenses/sources` по составу поставки.
- Приложенные уведомления стандартной библиотеки относятся к Rust 1.90.0. При выпуске на другом инструментарии сверьте их с `share/doc/rust/COPYRIGHT-library.html` из каталога, который возвращает `rustc --print sysroot`. Для другой среды компоновки проверьте также условия её распространяемых компонентов.

## Как устроен проект

| Файлы | Назначение |
|---|---|
| `src/main.rs`, `src/lib.rs` | Точка входа и общий код приложения с модульными тестами |
| `src/model.rs`, `src/view.rs`, `src/paint.rs` | Выбор показаний, пороги и отрисовка виджета |
| `src/menu.rs`, `src/dialog.rs`, `src/win/dialogs.rs` | Меню, диалоги и обработка ввода |
| `src/win.rs`, `src/win/backdrop.rs`, `src/win/backdrop/gaussian.rs` | Окно Win32, трей, настройки и размытие |
| `src/monitor.rs`, `bridge/Probe.cs` | Обмен кадрами показаний и чтение датчиков через LibreHardwareMonitor и Windows Storage |
| `assets`, `bridge/lib`, `vendor` | Ресурсы, DLL и исходники зависимостей Rust |
