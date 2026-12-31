# Benchmarks

Written by `python3 benchmarks/run.py`. Do not edit by hand: run it again.

| Measured |  |
| --- | --- |
| Date | 2026-12-31 |
| Version | cd75525 with uncommitted changes |
| System | Windows 11, AMD64 |
| Processor | Intel64 Family 6 Model 170 Stepping 4, GenuineIntel, 18 CPUs |
| Method | Median of 5 run(s) of `metabiblos convert`, including program start and writing the file |

## Conversion

| Book | Contents | To HTML | To ZIP site | Peak memory | HTML size |
| --- | --- | --- | --- | --- | --- |
| Markdown | 100,000 words | 0.09 s | 0.10 s | 8 MiB | 0.8 MiB |
| EPUB | 40 chapters, each with a picture | 0.14 s | 0.16 s | 9 MiB | 0.8 MiB |
| Text PDF | 300 pages | 0.76 s | 1.03 s | 79 MiB | 1.4 MiB |
| Picture PDF | 200 pages, each with a drawing and 3 formulas | 1.32 s | 1.30 s | 31 MiB | 4.4 MiB |

Peak memory is that of the import worker, which does the heavy part.

## Where PDF time goes

One import each, without writing the export.

| Book | Reading text | Working out layout | Cutting pictures | Other |
| --- | --- | --- | --- | --- |
| Text PDF | 0.37 s | 0.28 s | 0.00 s | 0.03 s |
| Picture PDF | 0.06 s | 0.03 s | 0.49 s | 0.47 s |

## Limits

- Text PDF: at most 10 s and 512 MiB.
- Result: all conversions worked and stayed within the limits.

The generated books are regular and simple. Real books vary more: use `--books FOLDER` to add your own.
