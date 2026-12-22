# ADR-010: Plugin, skills e publicação

Status: Aceito. Data: 2027-01-01.

## Decisão
Plugin do Claude Code com nove skills. `serve-data` é construída primeiro.

1. `serve-data`
2. `design-spec`
3. `generate-data`
4. `validate-data`
5. `import-source`
6. `inject-faults`
7. `extend-engine`
8. `seed-database`
9. `benchmark-data`

`load-test` fica para depois. Binário distribuído por release no GitHub. Repositório público desde o primeiro dia: sem chaves, sem dado real, sem marca de terceiro no nome. Nome: Spawn (plugin, pacote e binário `spawn-databuilder`; `spawn` sozinho está ocupado no crates.io, npm e PyPI).

Licença MIT.

Pendente: publicar o repositório e o primeiro release (o workflow existe, nunca rodou).

## Prazo
Meta de 2 semanas a 15 h por semana. Se apertar, o prazo estica e o escopo fica.
