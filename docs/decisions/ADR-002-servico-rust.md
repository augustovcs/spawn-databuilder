# ADR-002: Serviço em Rust como módulo principal

Status: Aceito. Data: 2027-01-01.

## Decisão
O serviço em Rust faz tudo o que não é do Claude. Ele nunca chama o Claude; o Claude fala com ele.

- Na primeira chamada de qualquer skill, o Claude compila o serviço na máquina (`scripts/ensure-service.sh`). Depois só liga e reutiliza.
- Nenhuma skill gera dados sem ele. O motor é uma biblioteca no mesmo pacote, testada sem HTTP.
- Escuta só em 127.0.0.1, sem login. Recusa `Host` de fora, requisições de navegador (`Origin`) e POST que não seja JSON.
- Só escreve em pasta nova, vazia ou criada por ele.

## Alternativas
- CLI sem serviço: mais simples, contraria a decisão de o serviço ser o centro.
- Serviço chamando a API do Claude: traz chave, custo e fila. Rejeitado.

## Consequências
Precisa de Rust na máquina enquanto não houver release com binário. Gerar a partir de uma spec salva não gasta token.
