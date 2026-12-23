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
principal da TUI:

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
`value`, `unit`, `footprint` e `datasheet` são opcionais.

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
usa o mesmo banco da TUI.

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
gerar uma lista de compras.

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

Durante o cadastro ou edição de um MPN, a ordem de consulta é Digi-Key,
Farnell e Mouser. Resultados só são aplicados quando o MPN retornado coincide
com o pesquisado. Os dados importados podem incluir fabricante, descrição,
categoria, footprint, parâmetros e referências URL.

Nunca versionar chaves de API, tokens OAuth ou arquivos de credenciais.

## Banco de dados e backups

Crie um backup pelo comando da aplicação:

```bash
cargo run -- --data-dir ./data backup
```

Também é possível restaurar um backup usando o comando `restore`. Faça cópias
antes de operações de manutenção e confirme a integridade do banco após a
restauração.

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
