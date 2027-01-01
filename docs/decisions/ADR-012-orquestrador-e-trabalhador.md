# ADR-012: a sessão do usuário só orquestra; um Claude isolado faz o trabalho

## Status
Aceito

## Data
2027-01-01

## Contexto
Numa geração de 2 GB para Postgres, a sessão principal fez o trabalho por conta própria: escreveu um conversor, chamou o serviço e carregou o banco sem ativar nenhuma skill. O resultado não dizia nada sobre o que o plugin consegue fazer para quem acabou de instalá-lo. O usuário pediu que o plugin sempre trabalhe por um agente isolado, com a skill ativada explicitamente.

## Decisão
- A entrada é a skill `spawn`. Ela coleta o pedido, grava `request.md` numa pasta nova e chama `scripts/delegate.py`. Não escreve spec, não chama o serviço, não carrega banco.
- `delegate.py` abre um `claude -p` só com este plugin (`--setting-sources project`), com o prompt começando em `/spawn-databuilder:build-dataset`, e imprime uma linha por passo para a sessão repassar.
- O trabalhador para com o plano; a sessão pergunta ao usuário e continua o mesmo trabalhador com `--reply`. No fim, a sessão abre `/graph` no navegador.
- Aprovação: o hook pergunta antes de abrir o trabalhador; a janela do serviço pergunta antes de cada geração. Dentro do trabalhador o hook fica desligado, porque ninguém responderia.

## Por que `claude -p` e não um sub-agente
Um sub-agente herda as skills, MCPs e instruções da sessão. O processo separado começa só com o plugin: gasta menos e mostra o que um usuário novo teria.

## Consequências
- O trabalhador tem `python`, `bash`, `docker exec` e `psql` liberados na pasta dele, sem perguntas. É o preço de rodar sem tela.
- Precisa de Python 3 e do `claude` no PATH.
