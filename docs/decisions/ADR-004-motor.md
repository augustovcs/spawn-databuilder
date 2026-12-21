# ADR-004: Motor de peças combináveis

Status: Aceito. Data: 2027-01-01.

## Decisão
O motor oferece peças genéricas (tipos, distribuições, referências, estados, tempo, campos derivados), nunca geradores prontos por plataforma. Quando faltar uma peça, a skill `extend-engine` escreve a função em Rust com teste, o autor revisa e ela passa a fazer parte do motor.

## Alternativas
- Um gerador por plataforma: não escala.
- Scripts livres em tempo de execução: perde reprodução e segurança.

## Consequências
A cobertura cresce com o uso. Uma peça nova exige recompilar.
