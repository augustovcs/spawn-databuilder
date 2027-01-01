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

## Trava de permissão
O hook `PreToolUse` (`hooks/hooks.json`, `scripts/guard-generate.sh`) faz o Claude Code pedir permissão a cada comando que chama `/generate`. Nos modos `default`, `acceptEdits` e `plan` a decisão é `ask`; nos demais é `deny`, porque a resposta pode não vir de uma pessoa. `SPAWN_UNATTENDED=1`, definido por quem abre o Claude Code, desliga o hook para eval e CI.

O hook lê o texto do comando. Um script separado ou uma URL montada em pedaços não é visto. Fechar isso exige que a aprovação aconteça dentro do serviço.

## Alternativas rejeitadas
- HTML gerado pelo modelo a cada pedido: inconsistente e custa tokens.
- Framework de frontend (React, Vite): exige Node e build só para duas páginas.
