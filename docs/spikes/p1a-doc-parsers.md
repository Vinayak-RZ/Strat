# P1-A reuse note

DOCX: ADOPT `zip` and read `word/document.xml`. PDF: a literal-string extractor for simple text PDFs. Both are tested on synthetic documents. A native PDF layout engine stays out until a real folder shows the literal extractor dropping text.

Named profiles are a struct (`name`, `folder`, `objective`, `long_sparse`). The shell stores one folder path for the session. Snapshot v2 is `prepare_next_snapshot`: the previous body is not edited.
