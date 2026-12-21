# ADR-008: Injeção de falhas

Status: Aceito. Data: 2027-01-01.

## Decisão
Dado sujo (nulos, duplicados, datas fora de ordem), falhas de negócio (recusa, reembolso, atraso) e picos de volume. Taxa configurável, desligado por padrão.

Cada falha injetada é registrada em `faults.jsonl`, para o validador separar erro proposital de defeito do motor.
