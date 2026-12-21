# ADR-006: Saídas

Status: Aceito. Data: 2027-01-01.

## Decisão
JSONL, SQLite e Postgres (script COPY), escritos em streaming. Meta: 1 GB em menos de 2 minutos num notebook comum. Medições em `bench/RESULTS.md`. Markdown só para amostra e relatório.

## Reprodução
Reprodução byte a byte vale para JSONL e Postgres. Em SQLite vale o conteúdo das linhas, porque os bytes do arquivo podem variar entre versões do SQLite.

## Alternativas
CSV e XLSX: adiados.
