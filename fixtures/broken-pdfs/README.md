# Broken and unusual PDFs

84 small files from the [pdf.js](https://github.com/mozilla/pdf.js) test collection, commit `ba31bdb1438e`, folder `test/pdfs`, unchanged. pdf.js is under the Apache License 2.0 (see `LICENSE`). Many files were attached to public bug reports, so individual documents may have other owners; they are here only to test reading. Remove any file whose owner objects.

`expected.json` records the reviewed outcome for each: an error code, or how many words are read. `cargo test -p metabiblos-parsers` checks it. After an intended change, run `make golden` and review the difference.

The complete set of 1,136 files (about 155 MB) is not stored here. `make broken-pdfs` downloads the same commit and checks it all, including deliberately damaged copies.
