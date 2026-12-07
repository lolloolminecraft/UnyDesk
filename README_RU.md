<div align="center">

<img src="assets/logo.svg" alt="UnyDesk logo" width="96" height="96" />

<h1>UnyDesk</h1>

<p><strong>Твой компьютер. Твой ИИ. Твой контроль.</strong></p>

<p>Фоновая автоматизация Windows для ИИ-агентов через Model Context Protocol.</p>

[![Release](https://img.shields.io/github/v/release/lolloolminecraft/UnyDesk?include_prereleases&style=flat-square&color=2563eb)](https://github.com/lolloolminecraft/UnyDesk/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-2563eb?style=flat-square)](LICENSE)
[![Windows](https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-0078D4?style=flat-square)](#требования)
[![Rust](https://img.shields.io/badge/Rust-Core-000000?style=flat-square&logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-v2-24C8DB?style=flat-square&logo=tauri&logoColor=white)](https://tauri.app/)
[![Stars](https://img.shields.io/github/stars/lolloolminecraft/UnyDesk?style=flat-square&color=EAB308)](https://github.com/lolloolminecraft/UnyDesk/stargazers)

<br />

<a href="https://github.com/lolloolminecraft/UnyDesk/releases/download/v1.0.0/UnyDesk-Portable-x64.zip"><img alt="Скачать Portable" src="https://img.shields.io/badge/Download-Portable%20x64-2563EB?style=for-the-badge&logo=windows&logoColor=white" /></a>
<a href="https://github.com/lolloolminecraft/UnyDesk/releases"><img alt="All releases" src="https://img.shields.io/badge/All-Releases-30363D?style=for-the-badge&logo=github" /></a>

[English](README.md) · [Русский](README_RU.md) · [Сообщить об ошибке](https://github.com/lolloolminecraft/UnyDesk/issues/new/choose)

</div>

---

## Зачем нужен UnyDesk?

Обычные инструменты автоматизации часто используют ту же мышь и активное окно, что и человек. UnyDesk предлагает другой подход: ИИ работает в своём пространстве, а пользователь продолжает заниматься своими делами.

UnyDesk — бесплатный MCP-мост с открытым исходным кодом для Windows. Ядро на Rust предоставляет инструменты управления рабочим столом, браузером, терминалом, файлами и мультимедиа.

> [!NOTE]
> **v1.0.0 — ранняя публичная версия (Pre-release).** Фоновая изоляция, совместимость и безопасность требуют проверки на реальных компьютерах. Сам UnyDesk не вводит платных квот на команды; внешние сервисы могут иметь свои ограничения.

## Возможности

| Модуль | Назначение |
| :--- | :--- |
| **Рабочее пространство** | Отдельный Win32 desktop, адресное управление окнами и просмотр рабочего пространства. |
| **Браузер** | Интеграция Chromium CDP и расширение Manifest V3. |
| **Терминал и файлы** | PowerShell, CMD, вывод и отмена команд, файловые операции. |
| **Зрение** | Скриншоты, обработка изображений, Windows OCR и извлечение кадров видео. |
| **Звук** | WASAPI loopback по разрешению пользователя и интеграция локального распознавания речи. |
| **MCP** | Streamable HTTP, STDIO, OAuth 2.1 / PKCE, доверенное сопряжение. |
| **Туннель** | Именованный Cloudflare Tunnel и защищённое хранение учётных данных. |
| **Интерфейс** | Tauri 2 + React, русский и английский языки, светлая и тёмная темы, журналы и статусы. |
| **Обновления** | Механизм GitHub Releases, резервное копирование и откат в разработке. |

## Как это работает

```mermaid
flowchart TD
    A["ChatGPT / совместимый MCP-клиент"] --> B["Авторизованное HTTPS / MCP"]
    B --> C["Cloudflare Tunnel"]
    C --> D["UnyDesk · ядро Rust"]
    D --> E["Рабочий стол ИИ"]
    D --> F["Браузер / CDP"]
    D --> G["CLI и файлы"]
    D --> H["Зрение и звук"]
    U["Рабочий стол пользователя"] -. "Локальный контроль и остановка" .-> D
```

Архитектура ориентирована на работу без захвата физического курсора и активного окна пользователя там, где это поддерживается. Не все приложения Windows допускают независимую фоновую автоматизацию.

## Скачать

| Вариант | Доступность |
| :--- | :--- |
| Portable · Windows x64 | [Скачать ZIP v1.0.0](https://github.com/lolloolminecraft/UnyDesk/releases/download/v1.0.0/UnyDesk-Portable-x64.zip) |
| Установщик · Windows x64 | Скрипты сборки есть в исходниках; EXE пока не прикреплён к v1.0.0. |
| Исходный код | [Репозиторий](https://github.com/lolloolminecraft/UnyDesk/tree/main) |
| Коды ошибок | [ERROR_CODES.txt](ERROR_CODES.txt) |

### Требования

- Windows 10 или Windows 11, 64-бит.
- WebView2 Runtime.
- Настроенный именованный Cloudflare Tunnel и hostname для удалённого подключения.
- MCP-клиент с поддержкой необходимой авторизации.
- Дополнительные мультимедийные зависимости для соответствующих функций при необходимости.

## Быстрый запуск

1. Скачай Portable ZIP, распакуй и запусти `UnyDesk.exe`.
2. В разделе **Home** укажи hostname, Tunnel ID и Tunnel Token.
3. Сохрани настройки, скачай `cloudflared` при необходимости и запусти туннель.
4. Скопируй HTTPS MCP endpoint, например `https://your-hostname.example/mcp`.
5. Настрой MCP-клиент с OAuth и подтверди сопряжение локально в UnyDesk.

Поддержка пользовательских MCP в ChatGPT зависит от клиента, тарифа и разрешений. Не публикуй токены туннеля и данные сопряжения.

## Безопасность

В основе проекта — локальное подтверждение, один доверенный клиент, DPAPI и системный звук только по разрешению. Специализированных инструментов камеры и микрофона нет. Широкий доступ к командной строке не является аппаратной песочницей; отдельный рабочий стол Windows не является полной границей безопасности.

> [!WARNING]
> Подключай только доверенные клиенты. Не открывай неавторизованный сервер выполнения команд. До проверки производственного ключа и цифровых подписей обновляй программу вручную из проверенных релизов.

[Политика безопасности](SECURITY.md) · [Подпись обновлений](docs/UPDATES_SIGNING.md)

## Сборка из исходников

Установи Rust (MSVC), Visual Studio C++ Build Tools, Node.js и Inno Setup 6. В корне проекта выполни:

```powershell
npm ci
npm run build
cargo test --workspace
cargo build --release -p unydesk
.\scripts\package-release.ps1
```

Скрипт сборки использует папку `dist-release/`. Подробнее: [BUILD.md](BUILD.md).

## Структура проекта

| Путь | Назначение |
| :--- | :--- |
| `crates/` | Системные модули Rust. |
| `src-tauri/` | Настольное приложение и команды Tauri. |
| `src/` | Интерфейс React / TypeScript. |
| `browser-extension/` | Расширение браузера. |
| `installer/`, `scripts/` | Установщик и упаковка релизов. |
| `docs/` | Техническая документация. |

## Документация

[Сборка](BUILD.md) · [История версий](CHANGELOG.md) · [Коды ошибок](ERROR_CODES.txt) · [Безопасность](SECURITY.md) · [Участие в разработке](CONTRIBUTING.md) · [Сторонние лицензии](THIRD_PARTY_LICENSES.txt)

## Создай свою версию

Проект открыт для сообщества. Создавай форки, модифицируй код, выпускай свои сборки и предлагай улучшения через Pull Requests. Оригинальный код распространяется по [MIT](LICENSE); сторонние компоненты сохраняют свои лицензии.

<div align="center">

**ИИ должен помогать работать, а не мешать.**

[Поставить звезду](https://github.com/lolloolminecraft/UnyDesk) · [Создать форк](https://github.com/lolloolminecraft/UnyDesk/fork) · [Предложить улучшение](https://github.com/lolloolminecraft/UnyDesk/issues)

</div>
