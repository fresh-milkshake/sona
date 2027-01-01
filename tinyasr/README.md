# TinyASR for Sona

Local Rust fork of [dkaraush/tinyasr](https://github.com/dkaraush/tinyasr/tree/82df8aaa266baacd80f54f80459028dd24e55b31) under [Apache 2.0](LICENSE).
Sona uses the Rust recognizer with a language selected per recording from the installed packs, local context hints and CPU optimizations.
The C ABI and language detector have been removed. Model weights and Silero VAD are installed separately.
