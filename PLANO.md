# PartNest

Sistema local e offline-first para controlar componentes eletrônicos, BOMs e
placas, com interface web local e TUI.

## Objetivo inicial

Entregar um executável Rust que use SQLite local, funcione sem internet e
permita:

- cadastrar componentes, fabricantes, MPNs e footprints;
- controlar quantidades por lote e localização física;
- importar BOMs exportadas pelo KiCad;
- versionar placas e suas BOMs;
- calcular componentes faltantes e quantidade de placas montáveis;
- registrar entradas, saídas, transferências, reservas e consumos;
- operar pelo navegador local ou pelo terminal;
- oferecer interface em português e inglês;
- exportar os dados em formatos abertos e realizar backup.

## Princípios

1. Offline por padrão; integrações online serão opcionais.
2. Binário único, sem exigir Docker, Node.js ou banco externo.
3. Histórico de estoque auditável; não alterar saldo sem registrar movimento.
4. BOMs de placas são versionadas e imutáveis após serem usadas em uma
   montagem.
5. Web, TUI e CLI reutilizam o mesmo domínio e os mesmos casos de uso.
6. Dados exportáveis em CSV, JSON e SQLite.
7. O servidor web escuta em `127.0.0.1` por padrão.

## Arquitetura planejada

```text
partnest/
├── crates/
│   ├── domain/       # entidades e regras de negócio puras
│   ├── database/     # SQLite, migrations e repositórios
│   ├── application/  # casos de uso
│   ├── api/          # API HTTP local
│   ├── web/          # handlers e templates HTML
│   ├── tui/          # interface de terminal
│   └── importers/    # KiCad, CSV, JSON e fornecedores
├── migrations/
├── fixtures/
├── tests/
└── Cargo.toml
```

Stack inicial:

- Rust estável;
- SQLite com WAL;
- `rusqlite` ou `sqlx`;
- `axum`;
- `ratatui`;
- `askama` ou `maud`;
- HTMX, se necessário para interações incrementais;
- `serde`, `csv`, `clap`, `thiserror` e `tracing`.

## Localização

Os idiomas suportados inicialmente serão:

- `pt-BR`: idioma padrão;
- `en`: inglês.

Regras:

1. Nenhum texto visível deve ficar espalhado nas regras de negócio.
2. Web, TUI e CLI devem usar as mesmas chaves de tradução sempre que possível.
3. O idioma deve ser selecionável na interface e na configuração do usuário.
4. `LANG`/`LC_ALL` poderá sugerir o idioma inicial da CLI e da TUI.
5. Se uma tradução não existir, usar inglês como fallback.
6. Datas, números e mensagens devem respeitar o idioma ativo, sem alterar os
   valores armazenados no banco.
7. Mensagens de erro devem possuir traduções específicas e acionáveis.

Estrutura planejada:

```text
locales/
├── en/
│   └── messages.ftl
└── pt-BR/
    └── messages.ftl
```

O banco armazenará códigos estáveis de idioma, como `en` e `pt-BR`, e não
textos traduzidos. Nomes de componentes, categorias, locais e observações
serão dados do usuário e permanecerão no idioma em que forem cadastrados.

## Modelo de dados inicial

Entidades principais:

- `part`: componente lógico, `part_number` do sistema, categoria, valor e
  unidade;
- `manufacturer`: fabricante;
- `manufacturer_part_number`: MPN do fabricante, fabricante e datasheet;
- `company_part_number`: código interno da empresa, único por empresa e
  utilizável em etiquetas, compras e relatórios;
- `part_alias`: identificadores alternativos, códigos antigos, nomes comuns e
  referências de outros sistemas;
- `external_reference`: identificador em fornecedor, fabricante, KiCad,
  Octopart, Digi-Key, Mouser, LCSC ou outra fonte;
- `part_parameter`: parâmetro técnico tipado, como resistência, capacitância,
  tensão, corrente, tolerância, potência ou temperatura;
- `part_relationship`: equivalente, substituto, compatível, incompatível,
  componente obsoleto ou sucessor;
- `reference`: recurso associado a uma entidade, como datasheet, manual,
  página web, desenho técnico, certificado, imagem ou arquivo local;
- `footprint`: nome e biblioteca KiCad;
- `cad_asset`: símbolo, footprint, modelo 3D e outros arquivos CAD;
- `supplier`: fornecedor;
- `location`: armário, caixa, gaveta ou bancada;
- `stock_lot`: lote físico, custo, quantidade e localização;
- `stock_balance`: saldo persistido por componente e local, com quantidade
  física, reservada e disponível;
- `stock_movement`: entrada, saída, transferência, ajuste, reserva ou consumo;
- `board`: placa/projeto;
- `board_revision`: revisão versionada da placa;
- `bom_line`: referência, componente, quantidade, DNP, perda esperada e
  observações;
- `bom_substitute`: substituto aprovado para uma linha específica de BOM;
- `build_order`: montagem planejada ou executada;
- `build_consumption`: consumo planejado, consumo real, perda e motivo;
- `loss_reason`: motivo padronizado de perda, como montagem, dano, teste,
  sucata, extravio ou ajuste de inventário;
- `purchase_list`: lista de compras gerada a partir de uma BOM;
- `purchase_line`: componente, quantidade faltante, fornecedor sugerido e
  observações;
- `purchase_receipt`: recebimento parcial ou total de uma lista de compras,
  vinculado aos lotes e movimentos gerados;
- `attachment`: arquivo local armazenado no banco ou no diretório de dados.

`part_number`, `manufacturer_part_number` e `company_part_number` serão campos
distintos. O MPN identifica o item segundo o fabricante; o company part number
identifica o item segundo a empresa; e o `part_number` identifica o registro
canônico dentro do PartNest. Nenhum desses campos deve ser usado
implicitamente como substituto de outro.

O banco armazenará o saldo corrente em `stock_balance`, incluindo a quantidade
disponível para uso. Os movimentos continuarão sendo o histórico auditável e
permitirão reconstruir e conferir esse saldo. Toda alteração deverá atualizar
saldo e movimento na mesma transação.

Para cada componente/local serão distinguidos:

- `quantity_on_hand`: quantidade física registrada;
- `quantity_reserved`: quantidade reservada para montagens;
- `quantity_available`: quantidade disponível para novas reservas,
  persistida para consultas rápidas e igual a `quantity_on_hand -
  quantity_reserved`.

Uma rotina de reconciliação deverá detectar divergências entre os movimentos e
o saldo persistido, sem corrigi-las silenciosamente.

## Identidade visual

O PartNest terá uma identidade limpa, moderna e funcional, adequada tanto para
consultas rápidas na bancada quanto para uso prolongado no navegador.

### Direção visual

- interface clara, com pouco ruído e foco em busca, saldo e ações;
- tabelas compactas, mas com espaçamento suficiente para leitura;
- hierarquia visual forte para diferenciar catálogo, estoque, BOM e montagem;
- ícones sempre acompanhados por texto ou tooltip;
- estados de estoque visíveis por texto, cor e símbolo;
- sem dependência de imagens externas ou fontes remotas.

### Tokens compartilhados

Web e TUI deverão usar uma definição comum de tokens:

- cores primárias, neutras, sucesso, aviso, erro e informação;
- espaçamento e densidade de componentes;
- estilos de título, texto, código e números;
- estados `normal`, `selecionado`, `desabilitado`, `sucesso`, `aviso` e
  `erro`;
- nomes e significados consistentes para ações.

Paleta inicial proposta:

| Token | Uso | Valor inicial |
|---|---|---|
| `primary` | ações principais e seleção | azul petróleo |
| `accent` | destaque de links e foco | teal |
| `success` | estoque disponível e operação concluída | verde |
| `warning` | estoque baixo ou atenção necessária | âmbar |
| `danger` | erro, falta ou ação destrutiva | vermelho |
| `surface` | cartões, painéis e áreas de trabalho | cinza muito claro |
| `background` | fundo principal | branco azulado |
| `text` | texto principal | grafite |

Os valores exatos serão definidos em arquivos de tema, não espalhados pelos
componentes. Um tema escuro poderá ser adicionado sem alterar as regras de
negócio.

### Web

- layout responsivo com navegação lateral ou superior;
- busca global acessível por atalho de teclado;
- dashboard com estoque baixo, movimentações recentes e ações rápidas;
- tabelas com ordenação, filtros, paginação e colunas configuráveis;
- formulários com validação próxima ao campo;
- confirmação explícita para saída, consumo e exclusão;
- suporte a teclado, leitores de tela, foco visível e contraste adequado;
- preferência de tema claro/escuro armazenada localmente.

### TUI

- navegação por teclado com atalhos consistentes;
- barra superior para contexto e estado do banco;
- painel principal, painel de detalhes e barra de ações;
- tabelas com seleção, filtros e ordenação;
- cores opcionais: a informação deve continuar compreensível em terminal
  monocromático;
- suporte a terminais pequenos, redimensionamento e Unicode opcional;
- mensagens de erro e sucesso em uma área fixa, sem poluir o histórico;
- atalhos exibidos na tela e documentados na ajuda.

### Organização técnica

Os tokens de tema ficarão em um módulo compartilhado do domínio de
apresentação, separado das regras de negócio. A camada web os converterá para
CSS e a TUI para estilos do `ratatui`. Testes de snapshot poderão validar
componentes visuais críticos e garantir que os temas continuem consistentes.

## Paridade entre web e TUI

Web e TUI serão interfaces equivalentes, não produtos com funcionalidades
diferentes. Toda operação disponível para o usuário deverá ter um fluxo
acessível nas duas interfaces:

- catálogo, identificadores, aliases e referências;
- consulta e movimentação de estoque;
- entrada manual e recebimento de compras;
- reservas, perdas e ajustes;
- placas, revisões e importação de BOM;
- análise de faltas e geração de lista de compras;
- planejamento, consumo e encerramento de montagem;
- relatórios, exportação, backup e configuração de idioma.

As duas interfaces chamarão os mesmos casos de uso da camada de aplicação.
Nenhuma regra de negócio será implementada diretamente em handler web ou tela
TUI. Comandos da CLI poderão compartilhar esses casos de uso, mas não serão
obrigatórios para executar os fluxos principais.

Cada funcionalidade nova deverá incluir:

1. uma tela ou fluxo web;
2. uma tela ou fluxo TUI;
3. mensagens traduzidas em `pt-BR` e `en`;
4. validação consistente e erros equivalentes;
5. teste do caso de uso independente da interface;
6. pelo menos um teste de integração da web e um teste de interação da TUI.

## Catalogação e referências cruzadas

Cada componente deverá poder ser encontrado por mais de uma chave:

- identificadores internos: `part_number` e `company_part_number`;
- identificadores do fabricante: fabricante e `manufacturer_part_number`;
- códigos de fornecedores e distribuidores;
- códigos antigos e aliases;
- valor nominal e parâmetros técnicos;
- categoria, tags e descrição;
- footprint, símbolo e modelo 3D;
- datasheet, desenho mecânico, foto e outros documentos;
- relações com equivalentes, substitutos, sucessores e itens incompatíveis.

### Escopo da primeira versão

O MVP implementará:

1. os três identificadores principais;
2. aliases e referências externas genéricas;
3. fabricante e fornecedor;
4. categoria, tags e descrição;
5. parâmetros técnicos com nome, valor, unidade e tolerância opcional;
6. footprint e referência de símbolo KiCad;
7. referências para datasheets, páginas web, manuais, desenhos, certificados
   e arquivos locais;
8. relações de substituição com observação e nível de confiança;
9. busca combinada por qualquer identificador, texto, tag ou parâmetro.

Uma `reference` deverá conter, no mínimo:

- entidade relacionada e tipo de recurso;
- título e descrição;
- URL, caminho local ou arquivo anexado;
- origem e data de acesso;
- observação do usuário;
- estado, como disponível, quebrado ou arquivado.

Uma referência poderá ser associada a qualquer entidade relevante, incluindo
componente, fabricante, MPN, fornecedor, placa, revisão, BOM ou ordem de
montagem. A associação será modelada separadamente do recurso, permitindo que
o mesmo datasheet ou documento seja reutilizado por vários componentes sem
duplicação.

Referências externas não devem ser armazenadas apenas como uma URL solta.
O modelo deve permitir adicionar depois checksum, versão do documento,
data de publicação, cache offline, metadados e múltiplas URLs para o mesmo
recurso. Documentos e arquivos anexados devem ser incluídos no backup.

Os parâmetros não serão limitados a colunas fixas por tipo de componente.
Cada categoria poderá declarar parâmetros próprios, preservando valor,
unidade, precisão e origem. Assim, resistores, conectores, CIs e componentes
mecânicos podem compartilhar o mesmo catálogo sem criar migrations para cada
novo atributo.

### Extensões futuras preparadas

Ficarão previstas, mas não serão necessárias para o MVP:

- IDs de distribuidores e APIs de preços;
- ciclo de vida: ativo, NRND, obsoleto e sucessor;
- RoHS, REACH, temperatura, grau automotivo e outras certificações;
- parâmetros elétricos condicionais, como tensão versus temperatura;
- taxas de perda por componente, processo, máquina ou ordem de montagem;
- variantes e equivalentes com regras de compatibilidade;
- símbolos, footprints e modelos 3D armazenados localmente;
- histórico de alterações e origem de cada dado;
- cache local de páginas e documentos para consulta offline;
- versionamento e checksum de documentos;
- sincronização com bibliotecas externas;
- múltiplas empresas ou workspaces com códigos internos independentes.

Para permitir essas extensões, referências externas, aliases, parâmetros e
relações serão tabelas próprias, com `source`, `source_id`, data de atualização
e observação. O domínio não dependerá de nomes específicos de fornecedores.
Campos essenciais permanecerão normalizados; atributos variáveis serão
armazenados em uma estrutura tipada e validada, não em texto sem semântica.

## Etapas de implementação

Cada etapa abaixo deve produzir uma versão executável. Uma etapa só termina
quando sua validação manual e seus testes automatizados passam. Nenhuma etapa
deve exigir funcionalidades de etapas posteriores.

### Etapa 1 — Bootstrap executável

**Escopo:** workspace Cargo, binário `partnest`, configuração de logs,
tratamento de erros, comandos básicos e qualidade de código.

**Entrega:** `partnest --help` e `partnest version` funcionam.

**Validação:**

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo run -- --help
cargo run -- version
```

**Concluída quando:** o projeto compila em uma máquina limpa e os comandos
acima passam sem banco ou conexão de rede.

### Etapa 2 — Configuração, localização e banco

**Escopo:** configuração de diretórios, seleção de idioma (`pt-BR` e `en`),
fallback para inglês, SQLite, migrations, WAL e `partnest init`.

**Entrega:** o usuário inicializa um banco local vazio em um comando.

**Validação:**

```bash
partnest init --data-dir ./data
partnest doctor --data-dir ./data
partnest --lang pt-BR --help
partnest --lang en --help
cargo test -p partnest-config -p partnest-database
```

**Testes obrigatórios:** criação idempotente, migration incompleta, idioma
desconhecido, fallback e abertura sem internet.

### Etapa 3 — Catálogo de componentes

**Escopo:** componentes, fabricantes, identificadores, aliases, referências
externas, referências documentais, categorias, tags, parâmetros técnicos,
footprints, anexos e relações de substituição, além das operações de criação,
edição, consulta e exclusão segura.

**Entrega:** catálogo persistente e pesquisável pela CLI.

**Validação:**

```bash
partnest add-part \
  --part-number PART-0001 \
  --company-part-number CMP-0001 \
  --manufacturer "Texas Instruments" \
  --manufacturer-part-number LM7805 \
  --description "Regulador linear 5 V"
partnest list-parts
partnest search --mpn LM7805
partnest search --company-part-number "CMP-0001"
partnest search --manufacturer-part-number LM7805
partnest search --tag "regulator"
partnest search --parameter "output_voltage=5 V"
partnest reference add --part PART-0001 --type datasheet \
  --url "https://example.com/lm7805.pdf"
cargo test -p partnest-domain -p partnest-application
```

**Testes obrigatórios:** `part_number` duplicado, MPN duplicado para o mesmo
fabricante, `company_part_number` duplicado, campos obrigatórios, busca parcial
por cada identificador, aliases e referências externas, conversão de unidades,
parâmetros inválidos, referência sem destino, URL inválida, arquivo ausente,
relações incompatíveis, transação revertida e preservação de dados após
reinício.

### Etapa 4 — Estoque e movimentações

**Escopo:** locais, lotes, entradas manuais, recebimentos de compras, saídas,
transferências, ajustes, perdas, motivos de perda, estoque mínimo, quantidade
disponível persistida e histórico auditável.

**Entrega:** o saldo corrente e a quantidade disponível são persistidos,
atualizados atomicamente com cada movimento e consultáveis por componente e
localização. O estoque poderá aumentar por entrada manual ou pelo recebimento
total/parcial de uma lista de compras.

**Validação:**

```bash
partnest stock-move --mpn LM7805 --quantity 2 --from "Gaveta A1" --to "Bancada"
partnest stock-out --mpn LM7805 --quantity 1 --location "Bancada"
partnest stock-in --mpn LM7805 --quantity 10 --location "Gaveta A1" \
  --source manual
partnest purchase receive --list PURCHASE-0001 --line 1 --quantity 10 \
  --location "Gaveta A1"
partnest stock --search LM7805
partnest stock-history --mpn LM7805
cargo test -p partnest-inventory
```

**Testes obrigatórios:** saldo insuficiente, quantidade negativa, transferência
atômica, concorrência, arredondamento, atualização de `quantity_available`,
perda registrada com motivo, entrada manual, recebimento parcial e total,
quantidade recebida acima da solicitada, reconstrução do saldo pelo histórico e
detecção de divergência.

### Etapa 5 — Interface web local

**Escopo:** servidor HTTP em `127.0.0.1`, dashboard, catálogo, estoque,
histórico, compras, recebimentos, BOMs, montagem, formulários, identidade
visual, mensagens em português/inglês e modo sem internet.

**Entrega:** todas as operações implementadas até a etapa anterior podem ser
executadas pelo navegador, sem depender da CLI.

**Validação:**

```bash
partnest serve --data-dir ./data
curl http://127.0.0.1:8080/health
cargo test -p partnest-api -p partnest-web
```

**Testes obrigatórios:** rotas principais, validação de formulários, respostas
de erro, troca de idioma, contraste e foco, responsividade básica, ausência de
acesso externo e operações equivalentes às da CLI.

### Etapa 6 — TUI e paridade de interfaces

**Escopo:** `partnest tui`, navegação por teclado, busca, catálogo, estoque,
compras, recebimentos, BOMs, montagem, relatórios, configuração de idioma,
tema compartilhado e operação em terminal monocromático. A TUI deve chamar os
mesmos casos de uso da web.

**Entrega:** todos os fluxos disponíveis na web também são operáveis sem
navegador.

**Validação:**

```bash
partnest tui --data-dir ./data --lang pt-BR
partnest tui --data-dir ./data --lang en
cargo test -p partnest-tui
```

**Testes obrigatórios:** comandos de domínio compartilhados, confirmação de
ações destrutivas, snapshots dos estados principais, terminal monocromático,
terminal pequeno, redimensionamento e ausência de dependência de rede.

### Etapa 7 — Placas e BOMs

**Escopo:** placas, revisões, BOM versionada, importação CSV/XML do KiCad,
resolução de componentes, perdas esperadas e cálculo de faltas/substitutos.

**Entrega:** uma BOM real do KiCad pode ser importada, revisada e consultada.
Ao selecionar uma revisão para montagem, o sistema informa componentes
faltantes e gera uma lista de compras com quantidades.

**Validação:**

```bash
partnest board create controller
partnest bom import --board controller --file fixtures/kicad-bom.csv
partnest bom check --board controller
partnest bom purchase-list --board controller --revision A
cargo test -p partnest-kicad -p partnest-bom
```

**Testes obrigatórios:** BOM válida, colunas desconhecidas, referências DNP,
quantidades, perda esperada, MPN não cadastrado, revisão imutável, lista de
compras baseada na quantidade disponível e arquivo malformado.

### Etapa 8 — Montagem e rastreabilidade

**Escopo:** reservas, ordens de montagem, consumo de estoque, perdas de
montagem, quantidade montável, custo, relatórios e etiquetas QR/barcode.

**Entrega:** o sistema informa se uma revisão pode ser montada considerando
perdas esperadas e registra separadamente consumo utilizado, componentes
perdidos e motivo da perda.

Para cada linha de BOM, o planejamento deverá distinguir:

- quantidade instalada na placa;
- quantidade adicional esperada como perda;
- quantidade reservada;
- quantidade efetivamente consumida;
- quantidade perdida, com motivo e observação.

O cálculo de disponibilidade usará a quantidade necessária para produção mais
a perda esperada, com arredondamento adequado à unidade do componente. Uma
perda real nunca será descartada silenciosamente: ela criará um movimento de
estoque e um registro de consumo da ordem de montagem.

Ao confirmar o consumo de uma montagem, o sistema deverá, na mesma transação:

1. diminuir a quantidade física do estoque;
2. diminuir a quantidade disponível;
3. liberar ou consumir a reserva correspondente;
4. registrar o consumo efetivo;
5. registrar perdas separadamente, quando existirem;
6. impedir o consumo se a quantidade disponível for insuficiente.

**Validação:**

```bash
partnest build plan --board controller --revision A
partnest build reserve --board controller --revision A --quantity 2
partnest build consume --board controller --revision A --quantity 1
partnest build loss --board controller --revision A --quantity 1 \
  --reason "assembly-damage"
partnest report stock
cargo test -p partnest-build -p partnest-reports
```

**Testes obrigatórios:** reserva concorrente, cancelamento, consumo parcial,
perda esperada, perda real, consumo maior que o previsto, estoque insuficiente,
substitutos, cálculo de custo, diminuição da quantidade disponível e saldo após
a montagem.

### Etapa 9 — Exportação, backup e integrações

**Escopo:** CSV/JSON, backup e restauração, API OpenAPI, integração HTTP com
KiCad e importadores opcionais de fornecedores.

**Entrega:** os dados podem ser transportados para outra instalação e o
projeto pode ser integrado a ferramentas externas.

**Validação:**

```bash
partnest export --format json --output export.json
partnest backup --output partnest-backup.zip
partnest restore --input partnest-backup.zip --data-dir ./restored
partnest api-spec --output openapi.json
cargo test --workspace
```

**Testes obrigatórios:** restauração em diretório vazio, round-trip de dados,
arquivos inválidos, compatibilidade da API e funcionamento offline quando os
provedores externos estiverem desabilitados.

## Critérios de aceitação do MVP

- Um novo usuário consegue inicializar o banco com um único comando.
- O sistema funciona sem conexão com a internet.
- É possível cadastrar um componente e armazená-lo em mais de um local.
- Toda alteração de estoque cria um movimento auditável.
- O banco persiste quantidade física, reservada e disponível.
- O saldo persistido coincide com os movimentos registrados ou é sinalizado
  pela rotina de reconciliação.
- Uma BOM do KiCad pode ser importada e associada a uma placa.
- O sistema informa componentes faltantes, quantidade montável e gera uma lista
  de compras.
- A montagem diminui atomicamente as quantidades utilizadas e disponíveis.
- Web, TUI e CLI produzem o mesmo resultado para a mesma operação.
- Backup e restauração funcionam em uma máquina limpa.
- A interface web, a TUI e a CLI podem operar em português e inglês.
- A troca de idioma não altera dados armazenados nem regras de negócio.
- O estoque pode ser aumentado manualmente ou pelo recebimento de uma lista de
  compras.
- `cargo fmt --check`, `cargo clippy -- -D warnings` e os testes passam.

## Primeiro marco integrado

As etapas 1 a 4 formam o primeiro marco funcional: banco local, catálogo e
estoque operáveis pela CLI, com localização e testes.

O marco será considerado concluído quando for possível executar:

```bash
partnest init --data-dir ./data
partnest add-part \
  --part-number PART-0001 \
  --company-part-number CMP-0001 \
  --manufacturer "Texas Instruments" \
  --manufacturer-part-number LM7805 \
  --description "Regulador linear 5 V"
partnest stock-in --mpn LM7805 --quantity 10 --location "Gaveta A1"
partnest stock --search LM7805
cargo test --workspace
```
