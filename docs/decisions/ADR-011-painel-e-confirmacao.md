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

## Aprovação humana
O token só garante que o volume foi calculado. A garantia de que uma pessoa disse sim vem de duas camadas:

1. **Janela do serviço** (`src/approve.rs`): depois do token, o próprio processo abre uma janela no desktop e só grava com o clique em "Sim". Vale para qualquer chamador. Não há variável de ambiente que desligue; só um build com a feature `unattended`, usado por CI e benchmark. Sem desktop, a geração é recusada.
2. **Hook do plugin** (`hooks/hooks.json`, `scripts/guard-generate.sh`): o Claude Code pede permissão antes de comandos que chamam `/generate` ou compilam a versão `unattended`. Em modos que não perguntam a uma pessoa, bloqueia.

`eval/run.py` pede uma aprovação para o benchmark inteiro e apaga o binário sem janela ao terminar.

## Limite conhecido
Um agente com acesso ao terminal roda com o teu usuário. Alterando o código, compilando a versão `unattended` fora do hook ou automatizando o mouse, ele ainda contorna; isso exige ação deliberada. E ele sempre pode escrever dados com um script próprio, sem o Spawn. A janela em macOS e Linux não foi testada.

## Mudança: uma confirmação só (2027-01-01)
A pergunta no chat e o pedido de permissão do hook em cima de `/generate` saíram: o usuário não quer confirmar duas vezes. A janela do serviço é a única confirmação. O hook ficou só para o build `unattended`. O que se perde: em modo `auto` ou sem permissões, o hook também bloqueava a geração; agora só a janela a segura.

## Alternativas rejeitadas
- HTML gerado pelo modelo a cada pedido: inconsistente e custa tokens.
- Framework de frontend (React, Vite): exige Node e build só para duas páginas.
