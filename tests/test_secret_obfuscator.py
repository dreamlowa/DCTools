import os
import tempfile
import unittest
from pathlib import Path

from secret_obfuscator import (
    decrypt_secret,
    encrypt_secret,
    load_or_create_key,
)


class SecretObfuscatorTests(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.cfg = Path(self._tmp.name) / "DCTools_config.json"

    def tearDown(self):
        self._tmp.cleanup()

    def test_empty_values_untouched(self):
        key = b"k" * 32
        self.assertEqual(encrypt_secret(key, ""), "")
        self.assertEqual(decrypt_secret(key, ""), "")

    def test_roundtrip(self):
        key = b"k" * 32
        for value in ("secret-token-123", "русский токен с пробелами", "a" * 500):
            encrypted = encrypt_secret(key, value)
            self.assertNotEqual(encrypted, value)
            self.assertTrue(encrypted.startswith("enc:v1:"))
            self.assertNotIn(value, encrypted)
            self.assertEqual(decrypt_secret(key, encrypted), value)

    def test_plaintext_passthrough(self):
        # старый открытый формат — возвращается как есть
        key = b"k" * 32
        self.assertEqual(decrypt_secret(key, "plain-token"), "plain-token")

    def test_corrupted_tag_returns_as_is(self):
        key = b"k" * 32
        encrypted = encrypt_secret(key, "token")
        corrupted = encrypted[:-2] + "xx"
        self.assertEqual(decrypt_secret(key, corrupted), corrupted)

    def test_different_keys_cannot_decrypt(self):
        enc = encrypt_secret(b"k" * 32, "token")
        # чужой ключ не даст тот же токен (вернётся как есть из-за тега)
        self.assertEqual(decrypt_secret(b"z" * 32, enc), enc)

    def test_load_or_create_key_stable(self):
        key1 = load_or_create_key(self.cfg)
        key2 = load_or_create_key(self.cfg)
        self.assertEqual(key1, key2)
        self.assertGreaterEqual(len(key1), 32)

    def test_key_file_next_to_config(self):
        load_or_create_key(self.cfg)
        self.assertTrue(self.cfg.with_name("DCTools_config.key").is_file())

    def test_load_or_create_key_handles_readonly_dir(self):
        key = load_or_create_key(Path("Z:/definitely/not/exists") / "cfg.json")
        self.assertGreaterEqual(len(key), 32)


if __name__ == "__main__":
    unittest.main()