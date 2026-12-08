"""Обфускация секретов в конфиге DCTools.

Задача — чтобы токен MAX и ключ сервера отчётности не лежали в
DCTools_config.json открытым текстом: файл конфига часто попадает в руки
(логи, бэкапы, техподдержка), и любой, кто его откроет, не должен сразу
увидеть секреты.

Решение без внешних криптозависимостей (cryptography не тянем в сборку):
    * мастер-ключ генерируется один раз из os.urandom(32), хранится в
      отдельном файле DCTools_config.key рядом с конфигом с правами 0600;
    * значение шифруется XOR-потоком (HMAC-SHA256(key) как PRNG) и
      оборачивается в base64url c префиксом-маркером "enc:v1:";
    * к обфусцированной строке добавляется HMAC-тег, чтобы при ручной
      правке конфига повреждённое значение не расшифровалось молча.

Это НЕ криптостойкая защита (ключ лежит рядом), но полностью закрывает
сценарий «открыл JSON и увидел токен». Честно об этом говорит docstring и
комментарий в gui.py.
"""

from __future__ import annotations

import base64
import hashlib
import hmac
import os
from pathlib import Path

MARKER = "enc:v1:"
KEY_NAME = "DCTools_config.key"
_KEY_BYTES_REQUIRED = 32


def _derive_key(key: bytes) -> bytes:
    """Растягивает мастер-ключ до нужной длины через SHA-256 (XOR-поток)."""
    out = bytearray()
    block = b""
    while len(out) < _KEY_BYTES_REQUIRED:
        block = hashlib.sha256(block + key).digest()
        out.extend(block)
    return bytes(out[:_KEY_BYTES_REQUIRED])


def _xor_bytes(data: bytes, key: bytes) -> bytes:
    return bytes(b ^ key[i % len(key)] for i, b in enumerate(data))


def _tag(key: bytes, payload: bytes) -> str:
    return base64.urlsafe_b64encode(hmac.new(key, payload, hashlib.sha256).digest()).decode("ascii")


def _verify_tag(key: bytes, payload: bytes, tag: str) -> bool:
    expected = _tag(key, payload)
    return hmac.compare_digest(expected, tag)


def load_or_create_key(cfg_path: Path) -> bytes:
    """Возвращает мастер-ключ, создавая файл ключа рядом с конфигом."""
    key_path = cfg_path.with_name(KEY_NAME)
    try:
        if key_path.is_file():
            raw = key_path.read_bytes()
            if len(raw) >= _KEY_BYTES_REQUIRED:
                return raw
        key = os.urandom(_KEY_BYTES_REQUIRED)
        key_path.write_bytes(key)
        # ограничиваем доступ к файлу ключа (Unix-права; на Windows игнор)
        try:
            key_path.chmod(0o600)
        except OSError:
            pass
        return key
    except OSError:
        # не смогли ни прочитать, ни записать ключ — используем эфемерный:
        # шифрование в этой сессии не сработает между запусками, но приложение
        # не падает и старые открытые значения продолжают читаться.
        return os.urandom(_KEY_BYTES_REQUIRED)


def encrypt_secret(key: bytes, value: str) -> str:
    """Обфусцирует строку: MARKER + base64(XOR(payload)) + '.' + tag."""
    if not value:
        return value
    data = value.encode("utf-8")
    stream = _xor_bytes(data, _derive_key(key))
    payload = base64.urlsafe_b64encode(stream).decode("ascii")
    tag = _tag(key, data)
    return f"{MARKER}{payload}.{tag}"


def decrypt_secret(key: bytes, value: str) -> str:
    """Расшифровывает строку, созданную encrypt_secret.

    Вернёт исходную строку как есть, если она не зашифрована (старый
    открытый формат) или повреждена (тег не совпал).
    """
    if not value or not value.startswith(MARKER):
        return value
    try:
        body = value[len(MARKER):]
        payload_b64, tag = body.rsplit(".", 1)
        stream = base64.urlsafe_b64decode(payload_b64.encode("ascii"))
        data = _xor_bytes(stream, _derive_key(key))
        if not _verify_tag(key, data, tag):
            return value  # повреждено или ключ сменился — оставляем как есть
        return data.decode("utf-8")
    except Exception:
        return value


def encrypt_value(key: bytes, value: str) -> str:
    """Обёртка для чтения из Tk-переменной: пустое значение не трогаем."""
    return encrypt_secret(key, value)


def decrypt_value(key: bytes, value: str) -> str:
    """Обёртка для показа в Tk-переменной: пустое значение не трогаем."""
    return decrypt_secret(key, value)