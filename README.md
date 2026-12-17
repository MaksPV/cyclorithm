 <div align="center">

# Cyclorithm

[![CI](https://github.com/MaksPV/cyclorithm/actions/workflows/ci.yml/badge.svg)](https://github.com/MaksPV/cyclorithm/actions/workflows/ci.yml)
[![build](https://github.com/MaksPV/cyclorithm/actions/workflows/build.yml/badge.svg)](https://github.com/MaksPV/cyclorithm/actions/workflows/build.yml)
[![docs](https://github.com/MaksPV/cyclorithm/actions/workflows/docs.yml/badge.svg)](https://github.com/MaksPV/cyclorithm/actions/workflows/docs.yml)
[![Release](https://img.shields.io/github/v/release/MaksPV/cyclorithm)](https://github.com/MaksPV/cyclorithm/releases)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
![Rust](https://img.shields.io/badge/rust-stable-orange.svg)

**Cyclorithm — язык для описания циклических расписаний. Он позволяет задавать правила повторения событий, проверять расписания и получать список событий за указанный период времени.**

</div>

Документация, описание языка и примеры использования доступны на [сайте проекта](https://makspv.github.io/cyclorithm/).

## Быстрый старт

Для работы потребуется стабильная версия Rust и менеджер установки `rustup`.

Запустить пример расписания можно следующей командой:

```console
$ cargo run -p cyclorithm-cli -- run examples/valid/route.cyclo --start 2026-01-09T00:00:00 --end 2026-01-10T00:00:00
```

Команда выполнит расписание и выведет результат в формате JSON. В данном примере результат содержит 18 событий за пятницу, 9 января 2026 года.

Описание синтаксиса языка, дополнительные примеры и команды `next` и `check` приведены в [документации](https://makspv.github.io/cyclorithm/).

Готовые версии программы для Linux и Windows (x86-64 и ARM64) можно найти на [странице релизов](https://github.com/MaksPV/cyclorithm/releases).

## HTTP-сервер

В состав проекта входит `cyclo-serve` — HTTP-сервер, позволяющий выполнять расписания через HTTP-запросы.

Сервер принимает исходный текст расписания и параметры периода, за который необходимо получить события. В ответ он возвращает массив событий в формате JSON.

### Запуск

Запустить сервер можно командой:

```console
$ cargo run -p cyclorithm-serve
```

По умолчанию сервер принимает запросы на порту `8080`.

### Пример запроса

```console
$ curl -sS -X POST 127.0.0.1:8080/run \
    -H 'Content-Type: application/json' \
    -d '{"code": "<исходник>", "params": {"start": "2026-01-01", "end": "+1d"}}'
```

Тело запроса должно содержать следующие поля:

- `code` — исходный текст расписания;
- `params.start` — начало периода;
- `params.end` — конец периода;
- `params.libs` — дополнительные библиотеки (необязательное поле).

Порт сервера можно изменить с помощью переменной окружения `CYCLO_PORT`.

Для проверки доступности сервера предусмотрен адрес `GET /health`.

Дополнительные сведения, описание параметров и примеры запросов приведены в разделе [Интеграции](https://makspv.github.io/cyclorithm/ecosystem/integrations/#http-server).

### Запуск с помощью Docker

Сервер также можно собрать и запустить в Docker.

Сборка образа:

```console
$ docker build -t cyclo-serve:local .
```

Запуск контейнера:

```console
$ docker run -d --name cyclo-serve -p 127.0.0.1:8080:8080 cyclo-serve:local
```

## Разработка

Правила работы с исходным кодом, внесения изменений и организации разработки описаны в файле [`AGENTS.md`](AGENTS.md).

## Лицензия

Проект распространяется на условиях лицензии MIT. Полный текст лицензии находится в файле `LICENSE`.
