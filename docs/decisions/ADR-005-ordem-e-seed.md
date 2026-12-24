# ADR-005: Ordem de geração e reprodução

Status: Aceito. Data: 2027-01-01.

## Decisão
- Tabelas são geradas em ordem topológica: pai antes do filho.
- Cada linha deriva sua aleatoriedade de (seed, tabela, índice). Isso permite paralelizar sem mudar o resultado.
- A chave de uma linha é calculável pelo índice, então referenciar o pai não exige guardá-lo em memória.
- O algoritmo de números aleatórios é fixado por nome e versão.
- Ciclos entre tabelas são recusados na v1.

## Como ficou
Cada valor é função pura de (seed, tabela, posição, campo), com SplitMix64 escrito no próprio código. Filhos por pai ocupam posições `pai * max + k`, e `share` divide o valor do pai entre os irmãos sem guardar estado. Isso resolveu o caso de várias linhas previsto abaixo.

## Consequências
Regras que dependem de várias linhas (ex.: soma de reembolsos não passa do valor cobrado) precisam gerar pai e filhos juntos. É o ponto mais difícil do motor e merece protótipo primeiro.
