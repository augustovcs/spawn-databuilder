# ADR-011: painel web fixo e confirmação de tamanho

## Status
Aceito

## Data
2027-01-01

## Contexto
Quem pede os dados precisa ver a entrada usada, a spec, o resultado e os benchmarks. E uma geração de vários GB não pode começar sem a pessoa ter visto o volume.

## Decisão
- O serviço Rust serve `/graph` e `/benchmark`. Os templates são compilados no binário (`maud`, CSS próprio, SVG). O modelo não escreve HTML; uma seção só aparece quando a solicitação tem dados para ela.
- Cada geração é registrada em `~/.spawn/runs`, com um perfil calculado por amostragem do motor.
- Porta alta: 47613 ou a próxima livre, gravada em `~/.spawn/port`.
- `/generate` exige o token `confirm` devolvido por `/plan`. O token vale para os nomes de tabelas e campos e o tamanho: corrigir uma regra não pede nova confirmação, mudar schema ou volume pede.

## Limite conhecido
O serviço garante que o volume foi calculado antes, não que uma pessoa disse sim: quem chama pode pedir o plano e mandar o token em seguida. A pergunta ao usuário é instrução da skill `generate-data`, medida no eval (`eval/run.py`).

## Alternativas rejeitadas
- HTML gerado pelo modelo a cada pedido: inconsistente e custa tokens.
- Framework de frontend (React, Vite): exige Node e build só para duas páginas.
