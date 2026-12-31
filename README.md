# PartNest

Gerenciador offline-first de componentes eletrônicos, estoque, placas,
listas de compras e montagens. O projeto é uma aplicação Rust de binário
único que usa SQLite local e oferece interfaces CLI, TUI e Web.

## Requisitos

- Rust stable
- SQLite não é necessário no sistema: o projeto usa a biblioteca SQLite
  bundled pelo `rusqlite`

## Compilação

```bash
cargo build --locked
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo fmt --all -- --check
```

Para gerar uma versão otimizada:

```bash
cargo build --release --locked
```

## Uso rápido

Inicialize um diretório de dados e abra a TUI:

```bash
cargo run -- --data-dir ./data init
cargo run -- --data-dir ./data tui
```

O diretório de dados contém o banco `partnest.db`, backups e os tokens locais
da autenticação Digi-Key. Use `--data-dir` para manter bancos separados.

Verifique a instalação:

```bash
cargo run -- --data-dir ./data doctor
```

## Interfaces

### CLI

```bash
cargo run -- --help
cargo run -- --data-dir ./data list-parts
cargo run -- --data-dir ./data part-show --part PART-001
cargo run -- --data-dir ./data stock
```

Importe entradas de estoque em lote:

```bash
cargo run -- --data-dir ./data stock-import --file ./stock.csv
cargo run -- --data-dir ./data stock-import --file ./stock.xml
```

O CSV usa as colunas `part_number`, `quantity` e `location`; `lot`,
`unit_cost` e `source` são opcionais. O XML usa itens com atributos
equivalentes, por exemplo:

```xml
<stock>
  <item part_number="PART-001" quantity="10" location="Gaveta A1"
        lot="LOT-1" unit_cost="0.25" />
</stock>
```

`part_number`, `company_part_number` e `manufacturer_part_number` podem ser
usados como identificadores. Cada linha gera uma entrada de estoque separada.

Exporte todos os componentes em CSV, usando as mesmas colunas da tabela
principal da TUI e também a coluna `symbol`:

```bash
cargo run -- --data-dir ./data export \
  --format csv --output ./components.csv
```

Importe componentes a partir desse CSV:

```bash
cargo run -- --data-dir ./data part-import --file ./components.csv
```

As colunas obrigatórias são `part_number`, `company_part_number`,
`manufacturer`, `manufacturer_part_number` e `description`. `category`,
`value`, `unit`, `footprint`, `symbol` e `datasheet` são opcionais.

### TUI

```bash
cargo run -- --data-dir ./data tui
```

Na aba Componentes, use `/` para pesquisar, `A` para adicionar, `E` para
editar, `V` para visualizar, `X` para importar CSV, `l` para adicionar alias,
`g` para adicionar tag e `x` para exportar a tabela em CSV. A TUI oferece
fluxos guiados para catálogo, estoque, BOMs, compras e montagens. Na aba
Estoque, use `X` para importar CSV/XML e `x` para exportar a tabela em CSV.

### Web

Inicie o serviço local:

```bash
cargo run -- --data-dir ./data daemon --bind 127.0.0.1 --port 8080
```

Depois acesse <http://127.0.0.1:8080>. O serviço permanece local por padrão e
usa o mesmo banco da TUI. A busca em `/parts`, `/stock` e `/movements` (e nas
APIs `GET /api/v1/parts?search=`, `/api/v1/stock?search=` e
`/api/v1/movements?search=&type=`) usa os mesmos critérios do catálogo:
identificadores, fabricante, descrição, categoria, valor/unidade/footprint,
symbol, aliases, tags e parâmetros; em `/movements` a busca também cobre local,
motivo, origem e dados de compra, e `type` filtra por `purchase`, `receipt`,
`issue`, `transfer` ou `build-consumption`.

A interface Web segue o modelo de telas da TUI: cada tela combina uma tabela
selecionável com uma barra de ações composta por botões (os formulários de ação
abrem em diálogos/modal, sem campo de comando CLI livre). As ações de cada linha
ficam em um menu suspenso (`⋯`) ao final da linha, com ações simples e acesso
aos formulários de edição em diálogo, mantendo a altura das linhas uniforme e
evitando formulários inline nas tabelas. As ações cobrem
cadastro/importação/exportação de componentes, metadados do componente, todas
as operações de estoque (incluindo histórico, conferência, relatório, exclusão
de saldo/lote e transferência), placas/BOM (visualizar, verificar, relatório,
gerar lista de compras e importar CSV/XML por caminho ou upload), montagens
(planejar, preparar, reservar, consumir, perda, cancelar, status, excluir e
relatório), movimentações (filtro, consulta de lista, status e estorno),
exportação JSON/CSV/estoque, backup e restauração.

Na Web, `/` foca a busca da tela, `1`–`5` alternam Componentes, Estoque,
Placas/BOM, Montagens e Movimentação (`p`, `s`, `b` e `m` são atalhos diretos),
`a` foca a barra de ações, `r` atualiza, `d` volta ao painel, `?` abre a ajuda,
`Esc` fecha menus/diálogos e as setas/`Home`/`End` selecionam linhas (`Enter`
ou duplo clique abre o item). As tabelas podem ser ordenadas pelo cabeçalho
(colunas de ações não são ordenáveis); o
tema claro/escuro fica no topo; a barra de status mostra o estado atual. Após
uma ação, o link Voltar reaproveita a última URL da tela na sessão do
navegador, preservando filtros, página e seleção.

As listagens Web `/parts`, `/stock` e `/movements` são paginadas com navegação
Anterior/Próxima preservando os filtros, e as APIs `GET /api/v1/parts`,
`/api/v1/stock` e `/api/v1/movements` retornam o envelope
`{"items": [...], "page": 1, "page_size": 25, "total": 0, "total_pages": 1}`.
`page` é baseado em 1 e é limitado à última página quando ultrapassa o fim;
`page_size` usa padrão 25 e é limitado à faixa 1..=100. O OpenAPI em
`/api/v1/openapi.json` documenta todas as rotas, esquemas de requisição/
resposta, parâmetros de filtro e paginação e respostas de sucesso/erro.

Por padrão, o servidor escuta somente em `127.0.0.1`. Para acesso remoto,
execute atrás de um proxy reverso com HTTPS e defina `PARTNEST_WEB_TOKEN`; o
token é aceito como Bearer/Basic na API e como Basic no navegador (usuário
livre, senha igual ao token) e passa a proteger todas as rotas, inclusive
assets, `/health` e a API. Exemplo:

```bash
PARTNEST_WEB_TOKEN='troque-este-token' \
  cargo run -- --data-dir ./data daemon --bind 127.0.0.1 --port 8080
```

Mutações `POST` rejeitam `Origin` de outro host e `Sec-Fetch-Site: cross-site`
(proteção CSRF baseada em origem), e as respostas enviam CSP sem scripts/estilos
inline, `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff` e
`Referrer-Policy: no-referrer`. Sem token, a interface continua aberta para uso
local; não exponha o servidor diretamente em rede sem token e TLS.

## BOMs e montagens

Importe BOMs do KiCad e consulte disponibilidade:

```bash
cargo run -- --data-dir ./data bom import \
  --revision A --file ./nanolink-bom.csv

cargo run -- --data-dir ./data bom check \
  --board nanolink --revision A
```

A importação é direta: a revisão é informada pelo usuário e o nome da placa
é inferido do nome do arquivo (`nanolink-bom.csv` gera `nanolink`). Se a placa
ainda não existir, ela é criada automaticamente. Uma nova revisão mantém as
revisões anteriores; uma revisão já usada não pode ser alterada.

O fluxo de montagens permite planejar, reservar, consumir estoque, registrar
perdas e cancelar ordens. Quando houver falta de componentes, o PartNest pode
gerar uma lista de compras. Planejamento, reserva e consumo consideram os
substitutos aprovados das linhas da BOM, consumindo primeiro o componente
original e depois os substitutos. A alteração manual de status segue
`planned` → `reserved` → `in_progress`/`completed` (com `reserved` podendo ir
direto para `completed`); reservar valida o estoque disponível e concluir exige
e consome as reservas remanescentes, descontando perdas já registradas na
demanda restante, rejeitando reservas ausentes/extras, saltos/regressões e
estados terminais.

A entrada de estoque aceita custo unitário opcional e a saída aceita motivo
opcional em CLI, TUI, Web e API; quando omitidos na Web, são gravados `web`
como origem/motivo. O status das listas de compras (`waiting`/`executed`) é
alterado apenas manualmente e não é recalculado por recebimentos ou edições de
linhas; `bom purchase-show` lista apenas linhas ainda faltantes. Na página da
lista de compras (`/bom/purchase-list`), é possível alterar o status, excluir
listas `waiting` e vincular linhas órfãs a um componente do catálogo
diretamente, com propagação para a BOM e demais linhas órfãs da revisão
(inclusive em revisões imutáveis).

O estorno de movimentações de estoque (`stock-movement-delete`, ação Estornar
na Web e `D` em Movimentação na TUI) preserva o lançamento original e registra
uma movimentação compensatória inversa vinculada por `reversal_of`, visível no
histórico, na exportação JSON e na API junto com `reversed_by`. Cada
movimentação pode ser estornada uma vez; a compensação não pode ser estornada
e recebimentos de compras continuam bloqueados para estorno individual. No
estorno de uma saída, o lote recriado mantém quantidade e custo, mas não o
código do lote original.

## Busca em distribuidores

As consultas online são opcionais. O cadastro manual continua funcionando sem
internet ou credenciais.

### Digi-Key

Configure:

```bash
export DIGIKEY_CLIENT_ID='...'
export DIGIKEY_CLIENT_SECRET='...'
```

O fluxo OAuth salva os tokens localmente no diretório de dados. A API de
produção é usada por padrão; `DIGIKEY_API_BASE_URL` pode alterar o endpoint.

### Farnell

Configure:

```bash
export FARNELL_API_KEY='...'
export FARNELL_STORE_ID='pt.farnell.com'
```

### Mouser Electronics

Configure:

```bash
export MOUSER_API_KEY='...'
```

A ordem de consulta é Digi-Key, Farnell e Mouser; provedores não configurados
são ignorados. Resultados só são considerados quando o MPN retornado coincide
com o pesquisado. Os dados importados podem incluir fabricante, descrição,
categoria, footprint, parâmetros e referências URL.

A consulta está disponível em todas as interfaces:

- **TUI:** ao cadastrar/editar um componente, preenche os campos do formulário
  para revisão antes de salvar.
- **CLI:** `part-lookup --mpn MPN` exibe a proposta sem alterar o catálogo;
  `part-enrich --part IDENTIFICADOR` consulta os distribuidores configurados e
  aplica a proposta exata, ou recebe campos revisados explícitos (`--mpn`,
  `--distributor`, `--manufacturer`, `--description`, `--category`,
  `--footprint`, `--datasheet-url`, `--product-url`, `--reference-description`
  e `--parameter NOME=VALOR` repetível) para aplicar sem nova consulta.
- **Web:** o detalhe do componente (`/parts/view`) permite consultar via
  `/parts/lookup`, revisar/editar os campos e aplicar em `/parts/enrich`.
- **API:** `GET /api/v1/distributors/lookup?mpn=MPN` retorna a proposta em JSON
  sem alterar o catálogo; `POST /api/v1/parts/enrich` aplica os campos
  revisados.

Sem correspondência exata nada é alterado; se todos os provedores configurados
falharem, a consulta retorna erro com os motivos.

Nunca versionar chaves de API, tokens OAuth ou arquivos de credenciais.

## Banco de dados e backups

Crie um backup pelo comando da aplicação:

```bash
cargo run -- --data-dir ./data backup --output ./backup.db
```

A cada uso do banco, o PartNest cria no máximo um backup diário em
`backups/partnest-YYYY-MM-DD.db` (em horário local, com checkpoint WAL antes
da cópia). Também é possível restaurar um backup usando o comando `restore`:
na Web, o diálogo Restaurar da barra superior e o painel inicial permitem
escolher um backup diário ou informar outro caminho; na TUI, `a` → Restaurar
backup lista os backups diários ou oferece
informar outro caminho. Antes de substituir o banco, o `restore` grava um
backup automático `partnest.pre-restore-<timestamp>.db`; ainda não há limpeza
automática desses arquivos. Faça cópias antes de operações de manutenção e
confirme a integridade do banco após a restauração.

## Arquitetura

- `src/catalog.rs`: componentes, fabricantes, aliases, tags, parâmetros e
  referências
- `src/inventory.rs`: estoque, lotes, locais, movimentações e custos
- `src/bom.rs`: placas, revisões, BOMs, compras e recebimentos
- `src/build.rs`: planejamento, reservas, consumo e perdas
- `src/transfer.rs`: exportação, backup e restauração
- `src/tui.rs`: interface de terminal
- `src/web.rs`: servidor Web, API e apresentação local
- `src/digikey.rs`, `src/farnell.rs`, `src/mouser.rs`: integrações de busca

As regras de negócio são compartilhadas entre CLI, TUI e Web e permanecem
centradas nos módulos de domínio.

## Licença

MIT OR Apache-2.0
