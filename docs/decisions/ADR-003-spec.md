# ADR-003: Formato da spec

Status: Aceito. Data: 2027-01-01.

## Decisão
Um arquivo JSON versionado é o único contrato entre o Claude e o motor. Contém: tabelas, campos e tipos, relações, regras, distribuições, bancos de frases para texto livre, quantidade por tabela e seed. Cada regra extraída de documentação guarda o trecho de origem.

A spec só usa o que o motor conhece. Peça desconhecida gera erro com o nome do que falta.

Textos livres saem de um banco pequeno escrito pelo Claude uma vez; o motor combina (decidido no grilling).

Chave desconhecida também é erro, para um erro de digitação não passar em silêncio. A linguagem está em `docs/SPEC.md`.

## Alternativas
- YAML: mais legível, mais ambíguo na leitura.
- Código gerado pelo Claude a cada spec: mais flexível, não é reproduzível e executa código não revisado.
