# ADR-001: Escopo do produto

Status: Aceito. Data: 2027-01-01.

## Contexto
Testar sistemas pede muito dado (1 GB ou mais) e, quando a origem é uma API fechada ou paga, ele não existe.

## Decisão
Um construtor de dados sintéticos detalhados e coerentes a partir de schema de banco, OpenAPI, documentação, JSON de exemplo ou descrição em texto.

Fora do escopo: servidor que imita a API de terceiros, webhooks, CSV e XLSX, uso de dado pessoal real.

## Alternativas
- Gerador só da Stripe: estreito demais. A Stripe pode ser o primeiro caso de teste.
- Pedir os dados direto ao Claude: lento, caro e incoerente em volume.

## Consequências
Já existem ferramentas parecidas (mockdata, syda, skills de seed). O diferencial precisa ser medido (ADR-009).
