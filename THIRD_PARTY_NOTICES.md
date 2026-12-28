# Сторонние компоненты Thermo 1.0.1

[MIT](LICENSE) распространяется на собственный код, документацию и графику Thermo. У сторонних компонентов сохраняются исходные лицензии и уведомления. В [указателе компонентов](licenses/COMPONENTS.txt) перечислены правообладатели, источники и условия распространения. Файлы лицензий включены в поставку для чтения без подключения к сети.

## Получение показаний

Все 23 библиотеки в `bridge/lib` взяты без изменений из [LibreHardwareMonitor 0.9.6](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases/tag/v0.9.6). В готовой программе они находятся в `sensors`. [Реестр DLL](licenses/dotnet.json) содержит точные версии, контрольные суммы SHA-256, адреса пакетов, исходного кода и соответствующие файлы уведомлений.

| Компонент | Условия | Исходники или поставщик |
|---|---|---|
| LibreHardwareMonitorLib 0.9.6 | [MPL 2.0](licenses/MPL-2.0.txt) · [уведомления проекта](licenses/THIRD-PARTY-NOTICES.txt) | [Ревизия 3d331e3](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/tree/3d331e3370efb858411f19511373eff65a218701) · [исходники библиотеки](licenses/sources/LibreHardwareMonitorLib-0.9.6.zip) |
| DiskInfoToolkit 1.1.2 | [MPL 2.0](licenses/Toolkit-MPL-2.0.txt) | [Ревизия 25319ea](https://github.com/Blacktempel/DiskInfoToolkit/tree/25319eae5781e75bcf141e844ceab2afe94d40ea) |
| RAMSPDToolkit-NDD 1.4.2 | [MPL 2.0](licenses/Toolkit-MPL-2.0.txt) | [Ревизия 3b47b96](https://github.com/Blacktempel/RAMSPDToolkit/tree/3b47b960e0830fef344624ad5e389675d5f0a1ce), конфигурация Release_NDD |
| BlackSharp.Core 1.0.7 | [MPL 2.0](licenses/BlackSharp-LICENSE.txt) | [Ревизия c70b735](https://github.com/Blacktempel/BlackSharp/tree/c70b735c6cec123ee8a046ac4a0bc6c606f52cf0) |
| HidSharp 2.6.4 | [Apache 2.0](licenses/HidSharp.txt) | [NuGet](https://www.nuget.org/packages/HidSharp/2.6.4) |
| Microsoft.Bcl.* и System.* (18 DLL) | [MIT](licenses/Microsoft.txt) · [уведомления .NET](licenses/Microsoft/) | [Версии и ссылки для каждой сборки](licenses/dotnet.json) |

Исходный код первых четырёх библиотек доступен по ссылкам в таблице на условиях MPL 2.0. Совместимые сборки этих библиотек можно заменять в папке `sensors`.

В DiskInfoToolkit использованы фрагменты CrystalDiskInfo ([MIT, hiyohiyo](licenses/DiskInfoToolkit-NOTICES.txt)), а также [базы PCI и USB](licenses/Device-IDs.txt). Для каждой базы выбран вариант BSD-3-Clause, предусмотренный [PCI ID Repository](https://pci-ids.ucw.cz/) и [USB ID Repository](https://usb-ids.gowdy.us/).

## Модули PawnIO

В LibreHardwareMonitorLib встроены 12 модулей [PawnIO.Modules 0.2.2](https://github.com/namazso/PawnIO.Modules/releases/tag/0.2.2). Их двоичные файлы совпали с подписанными файлами этого выпуска. В исходном README папки ресурсов библиотеки сохранилось упоминание 0.1.6.

- [Исходники модулей, заголовки и инструкции сборки](licenses/sources/PawnIO.Modules-0.2.2.zip) · [исходная ревизия](https://github.com/namazso/PawnIO.Modules/tree/e12a858d952461ee2e919897cacbff7f905fe370)
- [LGPL 2.1 или более поздняя версия](licenses/LGPL-2.1.txt) для модулей. Заголовки в `include` содержат собственные уведомления 0BSD.
- [Хеши модулей и порядок замены](licenses/PawnIO.Modules.txt). Ограничений Thermo на изменение этих библиотек и обратную разработку для отладки таких изменений нет.

Драйвер [PawnIO](https://pawnio.eu/) устанавливается отдельно. Драйвер, его установщик, ключи подписи и компилятор Pawn в комплект не входят.

## Rust и шрифты

- [Реестр 50 пакетов Cargo](licenses/rust.json) и [тексты лицензий](licenses/Rust-dependencies.txt) охватывают прямые, транзитивные и платформенные зависимости. В реестре сохранены исходные обозначения лицензий из Cargo.toml пакетов. Для unicode-ident учтена лицензия данных Unicode.
- Для стандартной библиотеки Rust 1.90.0 приложены [уведомления](licenses/Rust/COPYRIGHT-library.html), [MIT](licenses/Rust/LICENSE-MIT.txt) и [Apache 2.0](licenses/Rust/LICENSE-APACHE.txt).
- Два встроенных подмножества [Inter](https://github.com/rsms/inter) получены из вариативного шрифта. Насыщенность 500 и 640, оптический размер 16. Для них действует SIL Open Font License 1.1. Сохранены [уведомление авторов Inter](licenses/Inter-OFL-2016.txt) и [уведомление из поставки Google Fonts](licenses/OFL.txt).

При передаче готового приложения сохраните вместе с ним файл LICENSE, этот документ и всю папку licenses, включая архивы исходников. При изменении зависимостей или инструментария проверьте версии, условия и комплект уведомлений заново.
