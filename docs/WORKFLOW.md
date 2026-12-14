# Fluxo implementado

## Visão geral

O sistema tem cinco áreas navegáveis:

1. **Componentes**: cadastro e edição do catálogo.
2. **Estoque**: saldos, entradas, retiradas e movimentação interna.
3. **Placas**: placas, revisões e BOM.
4. **Montagens**: ordens de montagem e seus estados.
5. **Movimentação**: listas de compras e chegadas de compra.

A tabela de montagens não contém mais a tabela de compras. O vínculo aparece na
coluna **Lista** e a linha fica vermelha quando existe uma lista gerada para a
montagem.

## Fluxo de uma montagem

### 1. Seleção

O usuário escolhe **Montagens > Adicionar**. A TUI abre uma lista com as placas
e revisões cadastradas, seguida do campo `Quantidade`.

### 2. Verificação da disponibilidade

O comando `build prepare` calcula a necessidade da BOM multiplicada pela
quantidade solicitada.

- Se todos os componentes estiverem disponíveis: a montagem é reservada.
- Se faltar pelo menos um componente: a montagem fica `planned` e uma única
  lista de compras é criada e vinculada pela coluna `purchase_lists.build_order_id`.

Não é criada lista de compras apenas porque uma montagem foi iniciada. A
condição é existir falta real de componente.

### 3. Estados da montagem

Uma montagem pode estar em:

- `planned`: falta componentes e aguarda compras.
- `reserved`: os componentes disponíveis foram reservados.
- `in_progress`: o processo de execução começou.
- `completed`: a montagem foi concluída.
- `cancelled`: a montagem foi cancelada.

O usuário pode alterar o status em **Montagens > Editar** com uma lista
navegável. Ao alterar diretamente para `completed`, as reservas pendentes são
consumidas do estoque uma única vez.

## Fluxo de compra

### Lista de compras

Uma lista é criada quando `build prepare` detecta falta. A lista contém:

- placa e revisão;
- montagem vinculada, quando aplicável;
- componentes necessários;
- quantidade disponível;
- quantidade faltante;
- quantidade recebida;
- estado.

Os estados válidos são:

- `waiting`: a compra ainda não foi totalmente recebida;
- `executed`: todas as faltas necessárias foram recebidas.

Estados antigos `open`, `partial` e `received` são migrados para
`waiting` ou `executed`.

### Chegada de compra

O usuário entra em **Movimentação > Adicionar** e seleciona uma lista de compras.
A chegada define componente, quantidade, local, lote opcional e custo opcional.

Ao executar a chegada:

1. A quantidade é registrada em `purchase_receipts`.
2. A linha correspondente da compra recebe o valor recebido.
3. Os componentes são adicionados ao estoque via `stock_in_transaction`.
4. Quando todas as faltas forem recebidas, a lista muda para `executed`.

Se faltar recebimento, a lista permanece `waiting`.

## Fluxo de perdas

**Montagens > Editar > Perda** abre uma lista dos componentes presentes na BOM
da montagem selecionada. O componente nunca é informado livremente.

O usuário escolhe o componente, informa quantidade e motivo. O domínio verifica
que o componente pertence à BOM da montagem e aplica a perda às reservas do
componente.

## Visualização

- **Montagens > Visualizar**: abre a BOM da placa/revisão da montagem selecionada.
- **Movimentação > Visualizar**: abre as linhas da lista de compras selecionada.
- **Movimentação > Adicionar**: registra uma chegada vinculada à lista selecionada.

## Tabela de montagens

A tabela inclui o vínculo da compra:

```text
ID | Placa | Revisão | Status | Planejado | Consumido | Instalado | Perdido | Lista | Custo
```

Quando `purchase_list` é diferente de zero, a linha da montagem é exibida em
vermelho.

## Navegação TUI

- `1` Componentes
- `2` Estoque
- `3` Placas
- `4` Montagens
- `5` Movimentação

As ações principais são exibidas diretamente no painel superior:

- `Adicionar`
- `Editar`
- `Deletar`
- `Visualizar`

No editor de campo, `↑/↓` seleciona o campo, `Enter` edita e `Esc` volta à lista
de campos sem fechar todo o formulário.
