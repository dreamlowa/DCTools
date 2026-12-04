# Сервер отчётности DC Tools

Принимает отчёт с вложениями от приложения и пересылает его в мессенджер MAX.
Нужен, чтобы **токен бота MAX не хранился на компьютерах пользователей**.

## Переменные окружения

| Переменная | Что это |
|------------|---------|
| `MAX_TOKEN` | токен бота MAX (владелец сервера) |
| `MAX_USER_ID` | кому пересылать отчёты (ваш user_id в MAX) |
| `FEEDBACK_KEY` | необязательный общий ключ: приложение присылает его в `X-Feedback-Key` |
| `PORT` | порт, по умолчанию 8080 |

## Запуск

Локально:

```bash
cd feedback_server
python -m venv .venv && .venv/Scripts/activate   # Windows
pip install -r requirements.txt                    # зависимостей нет, шаг можно пропустить
set MAX_TOKEN=... & set MAX_USER_ID=... & set FEEDBACK_KEY=...
python server.py
```

Проверка: `curl http://127.0.0.1:8080/health` → `{"status": "ok", "max": true}`.

Docker:

```bash
docker build -t dctools-feedback .
docker run -p 8080:8080 -e MAX_TOKEN=... -e MAX_USER_ID=... -e FEEDBACK_KEY=... dctools-feedback
```

## Публикация

Любой хост с HTTPS: VPS + nginx/caddy, Render, Railway, Fly.io.
Нужен адрес вида `https://feedback.example.ru/feedback` — его вписывают
в приложении в «Сервер отчётов…».

## Как включить в приложении

1. «Справка → Сообщить об ошибке» → кнопка «Сервер отчётов…».
2. Указать адрес `https://…/feedback` и ключ (если задан `FEEDBACK_KEY`).
3. Отправлять отчёты как обычно — токен MAX больше не нужен.

Если адрес сервера пуст, приложение работает по-старому: напрямую в MAX
по токену либо через GitHub.
