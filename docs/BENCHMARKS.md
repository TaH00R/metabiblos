# Benchmarks

Written by `python3 benchmarks/run.py`. Do not edit by hand: run it again.

| Measured |  |
| --- | --- |
| Date | 2026-12-31 |
| Version | 1eb294d |
| Before | 6cfb6a7, before pages were read in parallel |
| System | Linux 6.18.44-fc-v5796, aarch64 |
| Processor | aarch64, 2 CPUs |
| Method | Median of 5 run(s) of `metabiblos convert`, including program start and writing the file |

## Conversion

| Book | Contents | Before, to HTML | Now, to HTML | Speedup | To ZIP site | Peak memory | HTML size |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Markdown | 100,000 words | 0.02 s | 0.02 s | 1.5x | 0.02 s | 17 MiB | 0.8 MiB |
| EPUB | 40 chapters, each with a picture | 0.03 s | 0.02 s | 1.7x | 0.03 s | 17 MiB | 0.8 MiB |
| Text PDF | 300 pages | 1.06 s | 0.45 s | 2.3x | 0.58 s | 91 MiB | 1.4 MiB |
| Picture PDF | 200 pages, each with a drawing and 3 formulas | 1.00 s | 0.45 s | 2.2x | 0.44 s | 32 MiB | 4.4 MiB |

Peak memory is that of the import worker, which does the heavy part.

## Where PDF time goes

One import each, without writing the export.

| Book | Reading text | Working out layout | Cutting pictures | Other |
| --- | --- | --- | --- | --- |
| Text PDF | 0.26 s | 0.14 s | 0.00 s | 0.01 s |
| Picture PDF | 0.04 s | 0.02 s | 0.33 s | 0.02 s |

## Search in an exported book

The Markdown book above, 100 searches. Browser version, then times: 159.0.8154.112 load 39 ms; first search 12.2 ms; p50 4.1 ms; p95 5.0 ms

## Limits

- Text PDF: at most 10 s and 512 MiB.
- Result: all conversions worked and stayed within the limits.

The generated books are regular and simple. Real books vary more: use `--books FOLDER` to add your own.
