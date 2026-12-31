# Casos de Uso do PartNest

Este documento descreve os cenários de uso do PartNest do ponto de vista do
usuário, com base no comportamento implementado atualmente no código (CLI, TUI,
Web e API local). O objetivo é permitir revisão de correção e de completude:
cada caso lista ator, pré-condições, fluxo principal, regras/limitações,
resultado esperado e as interfaces que o expõem.

As seções finais consolidam uma matriz de disponibilidade por interface e uma
lista de pontos de atenção e lacunas observados.

## Convenções

- **CLI**: comandos executados por `partnest [--data-dir DIR] [--lang LANG] ...`.
- **TUI**: interface de terminal iniciada por `partnest tui`. O painel de ações
  mostra os atalhos da tela; `a` abre um menu interativo com as ações da tela e
  globais, `?`/`F1` exibe ajuda contextual e a paleta `:` executa comandos CLI
  equivalentes (exceto `tui`) dentro da TUI. As teclas `1..5` alternam apenas
  entre as telas.
- **Web**: interface HTTP local servida por `daemon` ou `serve`. Cada tela
  combina uma tabela selecionável com uma barra de ações de botões (os
  formulários abrem em diálogos/modal, sem campo de comando CLI livre), busca,
  ordenação por cabeçalho, barra de status e tema claro/escuro; `?` exibe os
  atalhos (`/` busca, `1`–`5` e `p`/`s`/`b`/`m` telas, `a` ações, `r`
  atualizar, `d` painel, setas/`Home`/`End`/`Enter` na tabela).
- **API**: endpoints JSON em `/api/v1/*` do mesmo servidor local.
- **—**: operação não exposta diretamente naquela interface. Pode existir no
  domínio ou em outra interface.
- Quantidades são números decimais positivos; a maior parte dos fluxos usa
  quantidades inteiras na prática, mas o domínio valida apenas `> 0`.
- Identificador de componente pode ser `company_part_number`, `part_number`,
  `manufacturer_part_number` ou alias, nessa ordem de prioridade, conforme o
  fluxo.

## Atores

- **Operador de bancada/engenheiro**: mantém catálogo, estoque, placas, BOMs e
  executa montagens.
- **Comprador**: acompanha listas de compras, recebe itens e consulta faltas.
- **Administrador local**: inicializa banco, opera servidor, exporta, faz
  backup e restauração, escolhe idioma/diretório de dados.
- **Integrador/automação**: consome a API local e/ou scripts de CLI.

## Visão geral do fluxo operacional

1. Inicializar o banco local (`init`) e abrir TUI ou Web.
2. Cadastrar/importar componentes no catálogo.
3. Registrar ou importar entradas de estoque por local e lote.
4. Criar placa e importar a BOM do KiCad (CSV ou XML) em uma revisão.
5. Consultar disponibilidade e custo da BOM.
6. Preparar a montagem: se houver estoque, reservar; se faltar, criar ordem
   `planned` e lista de compras vinculada.
7. Receber as compras faltantes no estoque.
8. Consumir os componentes da montagem, registrar perdas e, ao concluir,
   adicionar a placa montada ao estoque (opcional).
9. Consultar relatórios de estoque, BOM, montagens e movimentações.
10. Exportar dados e gerar backups periodicamente.

---

## 1. Administração e operação local

### UC-ADM-01 — Inicializar e diagnosticar o banco local

- **Ator:** Administrador local.
- **Pré-condições:** Acesso ao sistema de arquivos do diretório de dados.
- **Fluxo principal:**
  1. Executar `init` para criar o diretório, abrir o banco SQLite local e
     aplicar as migrações.
  2. Executar `doctor` para conferir a existência do banco e a quantidade de
     migrações aplicadas.
  3. Opcionalmente consultar `version` ou `--help`.
- **Regras e limitações:**
  - O diretório padrão é `PARTNEST_DATA_DIR`, depois
    `$XDG_DATA_HOME/partnest`, depois `$HOME/.local/share/partnest` e, por fim,
    `./data`; `--data-dir` sobrescreve a escolha.
  - `doctor` exige banco existente e falha se ele não tiver sido inicializado.
  - O banco usa `PRAGMA foreign_keys = ON`.
- **Resultado esperado:** Banco inicializado e íntegro; `doctor` informa
  `PartNest database OK` com o número de migrações.
- **Interfaces:** CLI (`init`, `doctor`, `version`, `--help`).

### UC-ADM-02 — Iniciar interfaces e escolher idioma

- **Ator:** Administrador local / operador.
- **Pré-condições:** Banco inicializado ou permissão para que `serve`/`daemon`
  o inicializem.
- **Fluxo principal:**
  1. Iniciar a TUI com `tui`.
  2. Ou iniciar o serviço local com `daemon` ou `serve`, opcionalmente com
     `--bind` e `--port` (padrão `127.0.0.1:8080`).
  3. Acessar a interface Web e `/health`/`/api/v1/health`.
- **Regras e limitações:**
  - Idioma aceito: `en`, `en-US`, `C`, `pt`, `pt-BR`, `pt_BR`; `--lang`
    sobrescreve a detecção por variáveis `LANGUAGE`, `LC_ALL`, `LC_MESSAGES` e
    `LANG`.
  - `daemon` e `serve` inicializam o banco, se necessário, antes de subir o
    servidor.
  - A TUI executa comandos da paleta `:` com o mesmo banco e idioma e aplica
    migrações pendentes ao carregar/atualizar os dados.
  - O servidor Web escuta `127.0.0.1` por padrão. Para uso remoto, deve ficar
    atrás de proxy reverso TLS e com `PARTNEST_WEB_TOKEN` definido; o token é
    aceito como Bearer/Basic na API e Basic no navegador (usuário livre, senha
    igual ao token) e protege todas as rotas, inclusive assets, `/health` e a
    API. Sem token, continua aberto para uso local.
  - Mutações `POST` rejeitam `Origin` de outro host e
    `Sec-Fetch-Site: cross-site`; respostas incluem CSP sem scripts/estilos
    inline, `X-Frame-Options: DENY`, `X-Content-Type-Options: nosniff` e
    `Referrer-Policy: no-referrer`.
- **Resultado esperado:** TUI ou Web disponível no idioma escolhido, usando o
  diretório de dados selecionado; `/health` responde `ok`.
- **Interfaces:** CLI (`tui`, `daemon`, `serve`), TUI, Web, API (`/health`).

### UC-ADM-03 — Exportar dados e tabelas

- **Ator:** Administrador local / integrador.
- **Pré-condições:** Banco existente; caminho de saída informado.
- **Fluxo principal:**
  1. Executar `export --format json --output arquivo.json` para exportar todos
     os dados em JSON.
  2. Executar `export --format csv --output componentes.csv` para exportar o
     catálogo em CSV.
  3. Executar `export --format stock-csv --output estoque.csv` para exportar os
     saldos em CSV.
- **Regras e limitações:**
  - O JSON (`format: "partnest-json"`, `version: 2`) inclui catálogo, aliases,
    parâmetros, tags, referências, saldos, lotes, movimentações, placas/BOM,
    substitutos, listas/linhas/recebimentos de compras, ordens, reservas e
    consumos/perdas de montagem.
  - O CSV de catálogo usa as colunas `part_number`, `company_part_number`,
    `manufacturer`, `manufacturer_part_number`, `description`, `category`,
    `value`, `unit`, `footprint`, `symbol` e `datasheet`.
  - O CSV de estoque usa `part_number`, `location`, `quantity_on_hand`,
    `quantity_reserved`, `quantity_available`, `company_part_number`,
    `manufacturer_part_number`, `value` e `unit`.
  - Na Web, o diálogo Exportar dados da barra superior e o painel inicial
    aceitam `json`, `csv` (componentes) e `stock-csv` (estoque); as telas
    Componentes e Estoque também expõem o botão Exportar CSV na barra de
    ações. A API expõe `POST /api/v1/export` com os mesmos formatos. Na TUI, `x` exporta CSV de componentes/estoque; o menu `a` →
    Exportar JSON abre o wizard de exportação JSON, e a paleta `:` aceita o
    comando `export` completo.
- **Resultado esperado:** Arquivo gravado no caminho informado e mensagem de
  confirmação.
- **Interfaces:** CLI (`export`), TUI (`x` nas telas de componentes/estoque,
  `a` → Exportar JSON e `:`), Web (`/export`), API (`POST /api/v1/export`).

### UC-ADM-04 — Gerar backup e restaurar banco

- **Ator:** Administrador local.
- **Pré-condições:** Para backup, banco existente. Para restauração, arquivo de
  backup do PartNest válido.
- **Fluxo principal:**
  1. Executar `backup --output caminho.db` para copiar o banco atual (com
     checkpoint WAL antes da cópia).
  2. Executar `restore --input caminho.db` para substituir o banco local pelo
     backup; se já existir banco local, o sistema cria antes um backup
     automático `partnest.pre-restore-<timestamp>.db` no diretório de dados.
- **Regras e limitações:**
  - `restore` valida se o arquivo contém a tabela `_partnest_migrations`;
    arquivos que não sejam banco do PartNest são rejeitados.
  - Antes de substituir o banco, `restore` faz checkpoint WAL, copia o banco
    atual para o backup automático e remove os sidecars `-wal`/`-shm`; depois
    copia o backup escolhido e reaplica migrações.
  - Ao abrir inicializar/usar o banco, o sistema cria automaticamente um
    backup diário em `backups/partnest-YYYY-MM-DD.db` (uma vez por dia, em
    horário local, com checkpoint WAL antes da cópia); backups diários já
    existentes não são sobrescritos.
  - A mensagem de `restore` informa o caminho do backup automático gerado; não
    há política automática de retenção/limpeza dos backups diários ou
    pré-restauração.
  - Na Web, backup/restauração ficam no painel inicial e nos botões da barra
    superior: é possível restaurar escolhendo um backup diário da lista ou
    informar outro caminho (com confirmação), e a resposta retorna a mensagem
    do domínio; a API expõe `POST /api/v1/backup`
    e `POST /api/v1/restore` com as mesmas regras. Na TUI, o menu `a` expõe
    Backup e Restaurar backup; quando há backups diários, Restaurar backup
    lista-os para seleção, confirma a substituição do banco e oferece
    "Informar outro caminho..." para o wizard manual. A paleta `:` também
    aceita os comandos equivalentes (`backup`/`restore`).
- **Resultado esperado:** Backup criado ou banco restaurado com a mensagem de
  confirmação e, quando aplicável, o caminho do backup automático anterior.
- **Interfaces:** CLI (`backup`, `restore`), TUI (`a` → Backup/Restaurar
  backup e `:`), Web (`/backup`, `/restore`), API (`POST /api/v1/backup`,
  `POST /api/v1/restore`).

### UC-ADM-05 — Consultar painel e indicadores

- **Ator:** Operador / administrador.
- **Pré-condições:** Banco inicializado.
- **Fluxo principal:**
  1. Na Web, abrir `/` para ver os cartões de módulos e contadores: componentes,
     itens com estoque disponível, listas de compras `waiting` e ordens de
     montagem ativas (`planned`, `reserved`, `in_progress`).
  2. Na TUI, pressionar `d` para abrir o resumo com contadores e atalhos.
- **Regras e limitações:** O painel é apenas de leitura; não substitui os
  relatórios detalhados de estoque, BOM e montagem.
- **Resultado esperado:** Visão rápida dos números atuais do banco.
- **Interfaces:** TUI (`d`), Web (`/`), API — (há endpoints específicos de
  relatório).

### UC-ADM-06 — Consumir a API local

- **Ator:** Integrador/automação.
- **Pré-condições:** Servidor local em execução.
- **Fluxo principal:**
  1. Consultar `GET /api/v1/health` e `GET /api/v1/openapi.json`.
  2. Consultar catálogo/estoque com `GET /api/v1/parts?search=...&page=...&page_size=...`
     e `GET /api/v1/stock?search=...`, e o feed consolidado com
     `GET /api/v1/movements?search=...&type=...`, usando a mesma paginação.
  3. Consultar relatórios com `GET /api/v1/reports/stock`,
     `GET /api/v1/boms/check?board=...&revision=...` e
     `GET /api/v1/boms/report?board=...&revision=...`.
  4. Gerenciar o catálogo com `POST /api/v1/parts`, `/parts/update`,
     `/parts/delete`, `/parts/import`, `/parts/aliases`,
     `/parts/parameters`, `/parts/tags`, `/parts/references` e respectivas
     rotas `/update` e `/delete`.
  5. Consultar distribuidores com `GET /api/v1/distributors/lookup?mpn=...`
     (sem alterar o catálogo) e aplicar os dados revisados com
     `POST /api/v1/parts/enrich`.
  6. Gerenciar estoque com `POST /api/v1/stock/in`, `/stock/out`, `/stock/move`,
     `/stock/import`, `/stock/balance-delete`, `/stock/lot-delete`,
     `/stock/movement-delete`, além de `GET /api/v1/stock/reconcile`,
     `/stock/history?part=...` e `/reports/stock`.
  7. Gerenciar placas/BOM com `POST /api/v1/boards`, `/boards/update`,
     `/boards/delete`, `/boms/import`, `/boms/import-xml`,
     `/boms/purchase-lists`, `/boms/lines/update`, `/boms/lines/delete`,
     `/boms/lines/link`, `/boms/substitutes` e consultas `GET /boards`,
     `/boms/contents`, `/boms/check` e `/boms/report`.
  8. Gerenciar compras com `POST /api/v1/purchases/manual`, `/lines/update`,
     `/status`, `/receive`, `/delete` e consulta `GET /purchases/show`.
  9. Gerenciar montagens com `GET /api/v1/builds/plan` e `POST /builds/prepare`,
     `/reserve`, `/consume`, `/loss`, `/cancel`, `/status`, `/delete`, além de
     `GET /api/v1/builds/report`.
  10. Exportar/backup/restaurar com `POST /api/v1/export`, `/backup` e
      `/restore`.
- **Regras e limitações:**
  - A API cobre cadastro, importação, manutenção, consulta a distribuidores,
    compras, montagem e exportação/backup/restore; a busca de componentes e
    saldos usa os mesmos critérios amplos do catálogo e `GET /api/v1/movements`
    expõe o feed consolidado com filtros `search` e `type`.
  - Respostas de operações retornam JSON com `message`; relatórios retornam o
    texto do domínio em `message`, `report` ou `plan`. As listagens paginadas
    `GET /api/v1/parts`, `/api/v1/stock` e `/api/v1/movements` retornam
    `{"items": [...], "page": 1, "page_size": 25, "total": N, "total_pages": P}`.
  - `page` é baseado em 1 e valores abaixo de 1 viram 1; valores além da
    última página são limitados à última página. `page_size` usa padrão 25 e é
    limitado à faixa 1..=100. Listagens vazias retornam `page=1`,
    `total=0` e `total_pages=1`.
  - O OpenAPI em `/api/v1/openapi.json` documenta todas as rotas da API,
    métodos, descrições, parâmetros de consulta (incluindo `search`, `type`,
    `page` e `page_size`), esquemas de requisição e de resposta de sucesso/erro,
    incluindo o campo `symbol` e os envelopes paginados.
  - A API compartilha a proteção do servidor: escuta localmente por padrão e,
    quando `PARTNEST_WEB_TOKEN` é definido, exige Bearer/Basic em todas as
    rotas; mutações também rejeitam origem cruzada.
- **Resultado esperado:** Dados retornados em JSON ou operação aplicada com
  mensagem de sucesso.
- **Interfaces:** API.


### UC-ADM-07 — Operar a interface Web por tabelas e barra de ações

- **Ator:** Operador / administrador local ou remoto autenticado.
- **Pré-condições:** Servidor Web em execução e banco inicializado.
- **Fluxo principal:**
  1. Navegar pelo painel (`/`), Componentes (`/parts`), Estoque (`/stock`),
     Movimentações (`/movements`), Placas e BOMs (`/boards`) e Montagens
     (`/builds`) pela barra lateral ou pelas abas superiores.
  2. Selecionar uma linha da tabela com clique ou setas/`Home`/`End`; usar
     `Enter` ou duplo clique para abrir o item. Clicar no cabeçalho ordena a
     tabela localmente (colunas de ações não são ordenáveis).
  3. Abrir as ações da linha pelo menu suspenso `⋯` (um único botão por linha):
     ações diretas como abrir/editar/excluir/estornar/alterar status e botões
     que abrem formulários de edição em diálogo/modal, mantendo as linhas com
     altura uniforme. Usar os botões da barra de ações para abrir cada
     formulário da tela em um diálogo/modal; todas as ações de cadastro,
     manutenção, importação/exportação, conferência, relatórios, compras,
     montagens, backup e restauração estão disponíveis nos menus de linha, nos
     botões das telas correspondentes ou na barra superior (Exportar JSON,
     Backup, Restaurar).
  4. Focar a busca da tela com `/` (ou pelo campo de busca), filtrar/paginar e
     executar a ação; confirmar operações destrutivas (exclusões e restauração)
     no diálogo de confirmação. Após a ação, usar Voltar para retornar à última
     URL da tela na sessão, preservando filtros, página e seleção.
  5. Alternar tema claro/escuro no topo e consultar atalhos com `?` (ou botão
     Ajuda); `r` recarrega a tela e `a` foca a barra de ações.
- **Regras e limitações:**
  - A barra de ações exibe botões; não há campo para digitar comandos CLI
    livres na Web. As ações de linha ficam em menus suspensos `⋯` (fechados
    com `Esc`, clique fora ou rolagem), com posicionamento em viewport para não
    serem cortados pela rolagem horizontal/vertical das tabelas; sem JS, o
    `<details>` nativo continua abrindo o menu.
  - A seleção e a última URL da tela são guardadas por `sessionStorage` do
    navegador; a ordenação por cabeçalho é local e não altera a ordem
    persistida.
  - A proteção para acesso remoto segue UC-ADM-02: use token e TLS; sem token
    o servidor é destinado a uso local.
- **Resultado esperado:** Todas as operações acessíveis por botões e menus de
  linha em telas de tabela, com linhas uniformes, filtros, paginação, seleção e
  feedback de status preservados.
- **Interfaces:** Web.

---

## 2. Catálogo de componentes

### UC-CAT-01 — Cadastrar componente manualmente

- **Ator:** Operador.
- **Pré-condições:** Banco inicializado.
- **Fluxo principal:**
  1. Preencher os campos obrigatórios: `part_number`, `company_part_number`,
     `manufacturer`, `manufacturer_part_number` e `description`.
  2. Opcionalmente informar `category`, `value`, `unit`, `footprint`,
     `symbol`, moeda, alias, tag, parâmetro e referência.
  3. Salvar o componente.
- **Regras e limitações:**
  - `part_number` e `company_part_number` devem ser únicos no catálogo.
  - O fabricante é criado automaticamente se ainda não existir.
  - A CLI `add-part` aceita os campos principais e opcionais; na TUI/Web o
    cadastro também permite incluir alias, tag, parâmetro e referência no mesmo
    fluxo.
  - Moeda padrão é `BRL` quando não informada.
  - O campo `symbol` é aceito em todas as interfaces de cadastro/edição (CLI
    `add-part --symbol`/`part-update --symbol`, TUI, Web e API), na importação
    CSV, é exibido em `list-parts`/`part-show` e nas tabelas/detalhes Web,
    incluído nas exportações CSV e JSON e coberto pela busca ampla.
- **Resultado esperado:** Componente criado e disponível para busca e estoque.
- **Interfaces:** CLI (`add-part`), TUI (`A` na tela Componentes), Web
  (`/parts` → `/parts/add`), API (`POST /api/v1/parts`).

### UC-CAT-02 — Importar componentes de CSV

- **Ator:** Operador / administrador.
- **Pré-condições:** Arquivo CSV com cabeçalho e ao menos uma linha.
- **Fluxo principal:**
  1. Executar `part-import --file componentes.csv`, usar `X` na TUI (tela
     Componentes), o formulário de caminho/upload em `/parts` ou
     `POST /api/v1/parts/import` com `{"file": "..."}`.
  2. O sistema valida cada linha, cria fabricantes e componentes em transação.
- **Regras e limitações:**
  - Colunas obrigatórias: `part_number`, `company_part_number`, `manufacturer`,
    `manufacturer_part_number` e `description`.
  - Opcionais: `category`, `value`, `unit`, `footprint`, `symbol`,
    `datasheet`.
  - `datasheet` gera uma referência do tipo `datasheet` com URL.
  - Cabeçalhos aceitam variações normalizadas (por exemplo, `part` para
    `part_number`, `company_part` e `mpn`).
  - Se uma linha falhar, a importação inteira é revertida e a mensagem indica a
    linha e o erro.
- **Resultado esperado:** Todos os componentes válidos importados e mensagem com
  a quantidade.
- **Interfaces:** CLI (`part-import`), TUI (`X` ou `:`), Web
  (`/parts/import`, `/parts/import-upload`), API (`POST /api/v1/parts/import`).

### UC-CAT-03 — Listar, visualizar e pesquisar componentes

- **Ator:** Operador.
- **Pré-condições:** Catálogo com componentes (ou banco vazio, para listagem
  vazia).
- **Fluxo principal:**
  1. Listar com `list-parts` ou pela tela Componentes da TUI/Web.
  2. Visualizar detalhes com `part-show --part IDENTIFICADOR` (`V`/Enter na TUI
     ou `Abrir` na Web), incluindo aliases, tags, parâmetros e referências.
  3. Pesquisar com `search` na CLI, `/` na TUI, o campo de busca em `/parts` na
     Web ou `GET /api/v1/parts?search=` na API, filtrando por texto, número,
     código da empresa, MPN, tag ou parâmetro (`NOME=VALOR`).
- **Regras e limitações:**
  - A busca textual cobre campos do componente, fabricante, descrição,
    categoria, valor, unidade, footprint, symbol, aliases, tags e parâmetros; o
    resultado inclui símbolo e a URL de datasheet/referência quando houver.
  - A busca `--parameter` exige o formato `NOME=VALOR`.
  - Na TUI, `/` na tela Componentes executa a busca ampla (`search_parts`) e
    substitui a listagem; nas demais telas `/` apenas filtra localmente as
    linhas já carregadas (na tela Estoque isso não alcança fabricante,
    alias/tag/parâmetro).
  - A Web `/parts` tem busca por `search` e paginação com navegação
    Anterior/Próxima preservando o filtro; `/stock` e `GET
    /api/v1/stock?search=` reutilizam os mesmos critérios de busca do catálogo
    usados em `GET /api/v1/parts?search=` e `search_parts`; componentes sem
    saldo não aparecem em `/stock`.
  - A Web `/movements` oferece busca (`search`), filtro de tipo (`type`) e
    paginação preservando os filtros. A paginação Web e da API usa `page`
    (baseado em 1, limitado à última página quando ultrapassa o fim) e
    `page_size` (padrão 25, faixa 1..=100).
- **Resultado esperado:** Lista ou tabela filtrada e detalhes completos do
  componente selecionado.
- **Interfaces:** CLI (`list-parts`, `part-show`, `search`), TUI (`1`, `/`,
  `V`), Web (`/parts`, `/parts/view`), API (`GET /api/v1/parts`).

### UC-CAT-04 — Editar dados principais do componente

- **Ator:** Operador.
- **Pré-condições:** Componente existente.
- **Fluxo principal:**
  1. Selecionar o componente e abrir a edição.
  2. Alterar os campos desejados e salvar.
- **Regras e limitações:**
  - Identificadores únicos continuam sendo validados.
  - Na CLI, `part-update` exige apenas o identificador
    (`--part`/`--identifier`); campos não informados são preservados,
    inclusive a moeda atual. Para limpar um campo opcional (categoria, valor,
    unidade, footprint, symbol), informe-o vazio.
  - Na Web, a edição atualiza os dados principais; aliases, parâmetros, tags e
    referências têm formulários próprios de adicionar/atualizar/excluir, e o
    detalhe do componente oferece a exclusão do próprio componente. Na API,
    campos opcionais e moeda omitidos também são preservados.
  - Na TUI, o editor permite navegar por campos, editar e também gerenciar
    ações vinculadas (adicionar/editar/excluir aliases, parâmetros, tags e
    referências); ao salvar, envia os valores atuais dos campos (inclusive
    opcionais vazios para limpá-los) e preserva a moeda atual.
- **Resultado esperado:** Componente atualizado e visível com os novos dados.
- **Interfaces:** CLI (`part-update`), TUI (`E`), Web (`/parts/view` e
  `/parts/update`), API (`POST /api/v1/parts/update`).

### UC-CAT-05 — Gerenciar aliases, parâmetros e tags

- **Ator:** Operador.
- **Pré-condições:** Componente existente.
- **Fluxo principal:**
  1. Adicionar ou atualizar um alias informando valor e tipo
     (`datasheet`, `other` etc.; padrão `other`).
  2. Adicionar ou atualizar um parâmetro com nome, valor, unidade e tolerância
     opcionais.
  3. Adicionar ou atualizar uma tag (troca da tag antiga pela nova).
  4. Excluir um alias/parâmetro por `id` ou uma tag por valor, sempre vinculado
     ao componente informado.
- **Regras e limitações:**
  - Aliases e tags são únicos por componente conforme restrição do banco.
  - Alias atualizado é localizado por `id` e deve pertencer ao componente
    informado.
  - Parâmetro atualizado também exige `id` e vínculo com o componente.
  - As exclusões são escopadas ao componente: `alias delete --id ID --part
    COMPONENTE`, `parameter delete --id ID --part COMPONENTE` e `tag delete
    --part COMPONENTE --tag TAG`; registro inexistente ou de outro componente
    é rejeitado.
  - Na CLI existem `alias add/update/delete`, `parameter add/update/delete` e
    `tag add/update/delete`; na TUI há ações guiadas (`l`, `g`, etc.), opções
    de exclusão no editor do componente (com confirmação) e a paleta `:`; na
    Web há rotas `/aliases/add`, `/parts/alias/update`,
    `/parts/alias/delete`, `/parameters/add`, `/parts/parameter/update`,
    `/parts/parameter/delete`, `/tags/add`, `/parts/tag/update` e
    `/parts/tag/delete`. A API expõe `/api/v1/parts/aliases`,
    `/aliases/update`, `/aliases/delete`, `/parameters`,
    `/parameters/update`, `/parameters/delete`, `/tags`, `/tags/update` e
    `/tags/delete`.
- **Resultado esperado:** Metadados atualizados/excluídos e exibidos em
  `part-show` e na busca.
- **Interfaces:** CLI (`alias`, `parameter`, `tag`), TUI (ações/paleta e
  editor do componente), Web (formulários no detalhe do componente), API
  (`POST /api/v1/parts/aliases|parameters|tags` e `/update`/`/delete`).

### UC-CAT-06 — Gerenciar referências

- **Ator:** Operador.
- **Pré-condições:** Componente existente.
- **Fluxo principal:**
  1. Adicionar referência com tipo, título e ao menos URL ou caminho local;
     descrição é opcional.
  2. Atualizar referência por `id` vinculada ao componente.
  3. Excluir referência por `id` vinculada ao componente.
- **Regras e limitações:**
  - Toda referência precisa de `url` ou `local_path`.
  - A atualização e a exclusão exigem que a referência pertença ao componente
    informado (`reference delete --id ID --part COMPONENTE`).
  - Ao excluir o vínculo com o componente, o registro em
    `catalog_references` só é removido se não estiver mais vinculado a outro
    componente.
  - A Web oferece adição no detalhe do componente, atualização via
    `/parts/reference/update` e exclusão via `/parts/reference/delete`; a TUI
    oferece a ação de exclusão no editor do componente com confirmação.
- **Resultado esperado:** Referência listada no detalhe do componente e mantida
  nas exportações enquanto vinculada.
- **Interfaces:** CLI (`reference add/update/delete`), TUI (wizard/paleta e
  editor do componente), Web (`/references/add`, `/parts/reference/update`,
  `/parts/reference/delete`), API (`POST /api/v1/parts/references`,
  `/references/update`, `/references/delete`).

### UC-CAT-07 — Enriquecer componente com dados de distribuidores

- **Ator:** Operador com credenciais configuradas.
- **Pré-condições:** MPN informado; credenciais via variáveis de ambiente para
  ao menos um distribuidor (`DIGIKEY_CLIENT_ID`/`DIGIKEY_CLIENT_SECRET`,
  `FARNELL_API_KEY` ou `MOUSER_API_KEY`). A integração é opcional e o cadastro
  manual continua funcionando offline.
- **Fluxo principal:**
  1. Consultar sem alterar o catálogo:
     - CLI: `part-lookup --mpn MPN` exibe a proposta ou o motivo de ausência de
       correspondência.
     - Web: no detalhe do componente (`/parts/view`), o formulário "Consultar
       distribuidores" chama `/parts/lookup` e abre uma página de revisão com
       os campos retornados editáveis.
     - API: `GET /api/v1/distributors/lookup?mpn=MPN` retorna `mpn`, `matched`,
       `proposal` (distribuidor, MPN, fabricante, descrição, categoria,
       footprint, URLs e parâmetros) e `attempts` com o resultado de cada
       distribuidor configurado.
     - TUI: ao informar o MPN no wizard de cadastro/edição, os campos
       retornados são preenchidos no próprio formulário para revisão antes de
       salvar.
  2. A ordem de consulta é Digi-Key → Farnell → Mouser; provedores não
     configurados são ignorados e erros de um provedor não impedem a tentativa
     dos seguintes.
  3. Um resultado só é aceito quando o MPN retornado corresponde ao pesquisado
     (regra `matches_mpn`: igualdade ignorando maiúsculas/minúsculas ou sufixo
     de fornecedor após `-`/`,`); caso contrário, a consulta segue para o
     próximo provedor e registra o motivo.
  4. Aplicar explicitamente após revisão:
     - CLI: `part-enrich --part IDENTIFICADOR` refaz a consulta para o MPN do
       componente e aplica a proposta correspondente. Também aceita campos
       revisados explícitos para aplicar diretamente sem nova consulta:
       `--mpn`, `--distributor`, `--manufacturer`, `--description`,
       `--category`, `--footprint`, `--datasheet-url`, `--product-url`,
       `--reference-description` e `--parameter NOME=VALOR` (repetível).
     - TUI: concluir o wizard/salvar o componente com os campos revisados.
     - Web: revisar/editar os campos na página aberta por `/parts/lookup` e
       confirmar em "Aplicar dados revisados" (`POST /parts/enrich`).
     - API: enviar os campos revisados em `POST /api/v1/parts/enrich`
       (`part`, `mpn`, `distributor`, fabricante, descrição, categoria,
       footprint, URLs, descrição de referência e `parameters`).
- **Regras e limitações:**
  - Variáveis: `DIGIKEY_CLIENT_ID`/`DIGIKEY_CLIENT_SECRET` (e opcional
    `DIGIKEY_API_BASE_URL`), `FARNELL_API_KEY`/`FARNELL_STORE_ID` e
    `MOUSER_API_KEY`; com nenhum provedor configurado a consulta retorna erro
    explícito.
  - Tokens OAuth Digi-Key são salvos localmente no diretório de dados; não
    versionar credenciais.
  - Sem correspondência, a consulta retorna `matched: false`/`proposal: null`
    (ou mensagem com os provedores tentados) e não altera dados; se todos os
    provedores configurados falharem, retorna erro com as mensagens coletadas.
    `part-enrich` e `/parts/enrich` também recusam aplicar quando não há
    correspondência.
  - Ao aplicar, fabricante/descrição/categoria/footprint só são sobrescritos
    quando a proposta/revisão traz valor; parâmetros existentes com mesmo nome
    (ignorando maiúsculas/minúsculas) são atualizados preservando unidade e
    tolerância; referência `datasheet` (ou `product`, na falta de datasheet) é
    criada ou atualizada preservando título, caminho local e descrição
    existentes quando já preenchidos. Na CLI, campos revisados passam pelo mesmo
    caminho de normalização/aplicação da Web/API e não exigem provedores
    configurados; `--parameter` exige `NOME=VALOR`.
- **Resultado esperado:** Proposta retornada para revisão sem alteração do
  catálogo; após aplicação explícita, campos, parâmetros e referência do
  componente atualizados, com mensagem indicando distribuidor e MPN aplicados.
- **Interfaces:** CLI (`part-lookup`, `part-enrich`), TUI (wizard de
  cadastro/edição), Web (`/parts/lookup`, `/parts/enrich`), API
  (`GET /api/v1/distributors/lookup`, `POST /api/v1/parts/enrich`).

### UC-CAT-08 — Excluir componente

- **Ator:** Operador.
- **Pré-condições:** Componente existente e sem vínculos operacionais ou
  históricos em estoque, BOM, compras ou montagens.
- **Fluxo principal:**
  1. Executar `part-delete --part IDENTIFICADOR`, usar `D` na tela Componentes
     da TUI (com confirmação) ou o botão Excluir no detalhe do componente na
     Web (`/parts/delete`).
  2. O sistema verifica referências em `stock_balances`, `stock_lots`,
     `stock_movements`, `bom_lines`, `bom_substitutes` (como substituto),
     `purchase_lines`, `purchase_receipts`, `build_reservations` e
     `build_consumptions`.
  3. Se não houver vínculos, remove aliases, parâmetros, tags, vínculos de
     referência e o componente; referências de catálogo sem vínculo restante
     também são removidas.
- **Regras e limitações:**
  - Bloqueia se houver qualquer linha referenciando o componente nas tabelas
    acima, inclusive saldos zerados/lotes já consumidos que ainda possuam
    registro; a mensagem informa qual entidade referencia o componente.
  - Os metadados próprios do componente (aliases, parâmetros, tags e vínculos
    de referência) são removidos junto com ele; referências compartilhadas com
    outro componente permanecem.
  - A API expõe a mesma validação e mensagens em
    `POST /api/v1/parts/delete`.
- **Resultado esperado:** Componente e metadados próprios removidos, com
  mensagem `Deleted part ...`; se houver referências, a exclusão é recusada
  sem alterações.
- **Interfaces:** CLI (`part-delete`), TUI (`D` na tela Componentes +
  confirmação), Web (`/parts/delete`), API (`POST /api/v1/parts/delete`).

---

## 3. Estoque

### UC-EST-01 — Registrar entrada manual de estoque

- **Ator:** Operador.
- **Pré-condições:** Componente existente.
- **Fluxo principal:**
  1. Informar componente, quantidade, local e, opcionalmente, lote, custo
     unitário e origem.
  2. Confirmar a entrada.
- **Regras e limitações:**
  - Local é criado automaticamente se não existir.
  - A quantidade deve ser finita e maior que zero.
  - A entrada cria um lote de estoque, atualiza o saldo do componente/local e
    registra uma movimentação do tipo `receipt`.
  - Origem padrão na CLI é `manual`; na Web é `web`; na API é `api`.
  - Na TUI, o wizard de entrada coleta componente, quantidade, local, lote e,
    opcionalmente, custo unitário e origem. Na Web, `/stock/in` coleta
    componente, quantidade, local, lote e custo unitário opcional, gravando
    `source: "web"`. A CLI, a TUI, a Web e a API aceitam custo unitário; o
    valor, quando informado, deve ser finito e não negativo.
- **Resultado esperado:** Saldo `on_hand` aumentado no local informado e
  movimentação registrada.
- **Interfaces:** CLI (`stock-in`), TUI (`A` na tela Estoque e wizard),
  Web (`/stock` → `/stock/in`), API (`POST /api/v1/stock/in`).

### UC-EST-02 — Importar entradas de estoque em lote

- **Ator:** Operador / administrador.
- **Pré-condições:** Arquivo `.csv` ou `.xml` válido com ao menos uma linha.
- **Fluxo principal:**
  1. Executar `stock-import --file arquivo.csv` (ou `.xml`), usar `X` na tela
     Estoque da TUI, o painel de caminho/upload em `/stock` ou
     `POST /api/v1/stock/import` com `{"file": "..."}`.
  2. O sistema interpreta cada linha/item como uma entrada independente.
- **Regras e limitações:**
  - Extensão precisa ser `.csv` ou `.xml`.
  - Colunas/atributos obrigatórios: `part_number`, `quantity` e `location`;
    opcionais: `lot`, `unit_cost` e `source`.
  - Cada linha gera um lote e uma movimentação de entrada separados.
  - Importação é transacional: erro em uma linha impede a importação completa.
  - Na Web, `/stock/import-upload` grava arquivo temporário no diretório de
    dados e o remove após o processamento; sem extensão, o upload é inferido
    como XML quando o conteúdo começa com `<`, senão CSV.
- **Resultado esperado:** Todas as entradas importadas e mensagem com a
  quantidade de entradas.
- **Interfaces:** CLI (`stock-import`), TUI (`X`), Web (`/stock/import`,
  `/stock/import-upload`), API (`POST /api/v1/stock/import`).

### UC-EST-03 — Registrar saída de estoque

- **Ator:** Operador.
- **Pré-condições:** Saldo disponível suficiente no componente/local.
- **Fluxo principal:**
  1. Informar componente, quantidade, local e motivo (opcional na CLI, na TUI,
     na Web e na API).
  2. Confirmar a retirada.
- **Regras e limitações:**
  - A quantidade não pode exceder o disponível no local.
  - O consumo segue os lotes (FIFO por id) para calcular o custo e baixar
    `stock_lots` e `stock_balances`.
  - Gera movimentação `issue` com motivo.
  - Na TUI, o wizard de saída aceita motivo opcional e omite `--reason` quando
    vazio. Na Web, `/stock/out` coleta motivo opcional e usa `web` quando
    vazio; a CLI aceita `--reason` opcional (padrão `manual`) e a API aceita
    `reason` opcional (padrão `api`).
- **Resultado esperado:** Saldo reduzido e movimentação registrada.
- **Interfaces:** CLI (`stock-out`), TUI (`O` na tela Estoque), Web
  (`/stock/out`), API (`POST /api/v1/stock/out`).

### UC-EST-04 — Transferir estoque entre locais

- **Ator:** Operador.
- **Pré-condições:** Saldo disponível suficiente no local de origem; origem e
  destino diferentes.
- **Fluxo principal:**
  1. Informar componente, quantidade, local de origem e local de destino.
  2. Confirmar a transferência.
- **Regras e limitações:**
  - Origem e destino devem diferir.
  - O destino é criado automaticamente se não existir.
  - Lotes são transferidos mantendo custo/lote; saldos de origem e destino são
    atualizados e uma movimentação `transfer` é registrada.
- **Resultado esperado:** Saldo reduzido na origem e aumentado no destino.
- **Interfaces:** CLI (`stock-move`), TUI (`M` na tela Estoque), Web
  (`/stock/move`), API (`POST /api/v1/stock/move`).

### UC-EST-05 — Consultar saldos, histórico e movimentações

- **Ator:** Operador.
- **Pré-condições:** Banco inicializado.
- **Fluxo principal:**
  1. Consultar saldos por componente/local com `stock` (opcionalmente
     `--search`) ou pela tela Estoque da TUI/Web.
  2. Consultar o histórico de um componente com
     `stock-history --part IDENTIFICADOR`; na Web, o botão Histórico da barra
     de ações da tela Estoque abre `/stock/history?part=...`.
  3. Consultar o feed consolidado de movimentações na TUI (tela Movimentação),
     na Web (`/movements`, com busca e filtro de tipo) ou na API
     (`GET /api/v1/movements?search=...&type=...`).
- **Regras e limitações:**
  - Saldos exibem `on_hand`, `reserved` e `available`.
  - O feed combina entradas/saídas/transferências/consumos de estoque e listas
    de compras, com status da lista quando aplicável.
  - A busca de saldos (`stock --search`, `/stock?search=`, `GET
    /api/v1/stock?search=`) usa os mesmos critérios do catálogo: identificadores,
    fabricante, descrição, categoria, valor, unidade, footprint, symbol,
    aliases, tags e parâmetros.
  - Na TUI, `/` filtra localmente o feed/Tabela de saldos (na tela Estoque isso
    não alcança fabricante, alias, tag ou parâmetro). Na Web, `/movements` aceita
    `search` (componente e campos do catálogo, local, motivo, origem e dados de
    compra), `type` (`purchase`, `receipt`, `issue`, `transfer` ou
    `build-consumption`) e paginação (`page`/`page_size`) preservando os
    filtros na navegação, e oferece ações para linhas de compra (visualizar,
    alterar status, excluir somente `waiting`) e para movimentos de estoque
    elegíveis (`issue`, `transfer` e `receipt` que não seja de compra);
    recebimentos originados de lista de compras aparecem sem ação de exclusão.
  - A API `GET /api/v1/movements` retorna o mesmo feed consolidado no envelope
    paginado, aceitando os filtros `search` e `type` e `page`/`page_size`;
    `GET /api/v1/stock?search=` e `GET /api/v1/parts?search=` usam a busca ampla
    do catálogo e o mesmo envelope paginado. A Web `/stock` e `/parts` também
    paginam preservando `search`, e `/stock/history?part=...` exibe o histórico
    em tabela.
- **Resultado esperado:** Lista de saldos, histórico do componente ou tabela
  cronológica de movimentações.
- **Interfaces:** CLI (`stock`, `stock-history`), TUI (telas Estoque/
  Movimentação; `H` ou alias `V`/`v` na tela Estoque para histórico), Web
  (`/stock`, `/stock/history`, `/movements`), API (`GET /api/v1/stock`,
  `GET /api/v1/stock/history?part=...`, `GET /api/v1/movements`).

### UC-EST-06 — Gerar relatório de estoque e conciliar saldos

- **Ator:** Operador / administrador.
- **Pré-condições:** Banco com dados (ou vazio, para relatório vazio).
- **Fluxo principal:**
  1. Gerar relatório com `stock-report` ou na Web em `/reports/stock`.
  2. Executar `stock-reconcile` ou conferir pela Web em `/stock/reconcile`.
- **Regras e limitações:**
  - O relatório agrega por componente: em estoque, reservado, disponível e
    valor estimado com base em lotes × custo unitário; inclui linha `TOTAL`.
  - A conciliação compara `stock_balances` com a soma de `stock_lots` e verifica
    `available = on_hand - reserved`; divergências são listadas. Não corrige
    automaticamente.
- **Resultado esperado:** Relatório com totais ou mensagem
  `Stock reconciliation OK` / lista de discrepâncias.
- **Interfaces:** CLI (`stock-report`, `stock-reconcile`), TUI (`J` relatório
  e `C` conciliar na tela Estoque, menu `a` ou `:`), Web (`/reports/stock`,
  `/stock/reconcile`), API (`GET /api/v1/reports/stock`,
  `GET /api/v1/stock/reconcile`).

### UC-EST-07 — Excluir saldo, excluir lote ou estornar movimentação

- **Ator:** Operador.
- **Pré-condições:** Saldo ou lote existente e zerado (saldo também sem
  reservas e com lotes somando zero); para movimentação, registro existente e
  não originado de recebimento de compra.
- **Fluxo principal:**
  1. Excluir saldo zerado com `stock-balance-delete --part COMPONENTE
     --location LOCAL`, `D` na tela Estoque da TUI (`Delete balance`) ou
     `/stock/balance-delete` na Web.
  2. Excluir lote zerado com `stock-lot-delete --lot ID`, `L` na tela Estoque
     da TUI (`Delete lot`) ou `/stock/lot-delete` na Web.
  3. Estornar movimentação com `stock-movement-delete --movement ID`,
     `D` na tela Movimentação da TUI (com confirmação) ou
     `/stock/movement-delete` na Web.
- **Regras e limitações:**
  - `delete_stock_balance` exige `on_hand = 0`, `reserved = 0` e soma dos lotes
    do componente/local igual a zero; remove os lotes zerados e o saldo.
  - `delete_stock_lot` só remove lote com `quantity_on_hand` zero; lote com
    saldo positivo é recusado.
  - `reverse_stock_movement` (exposto pelo comando/rota
    `stock-movement-delete`) estorna em transação sem apagar o lançamento
    original: `receipt` consome lotes/baixa saldo no destino e cria uma saída
    compensatória; `issue` devolve quantidade/saldo, recria lote com o custo
    original e cria uma entrada compensatória; `transfer` move a quantidade de
    volta do destino para a origem e cria uma transferência compensatória na
    direção oposta. As compensações guardam quantidade, custo e motivo
    originais, `source` `reversal:ID` e vínculo `reversal_of` com o lançamento
    original. No estorno de `issue`, o lote recriado não preserva o
    `lot_code` original porque `stock_movements` não registra os lotes
    consumidos.
  - Cada movimentação pode ser estornada no máximo uma vez; a movimentação
    compensatória não pode ser estornada novamente (`already reversed`/
    `compensating entry`).
  - O lançamento original permanece no histórico, na exportação JSON e na API
    (`reversal_of`/`reversed_by`); Web e TUI exibem a relação do par
    (`Estorno de #ID`/`Estornado por #ID` e equivalentes em inglês) e ocultam a
    ação de estorno para itens já estornados ou compensatórios.
  - Movimentos cujo `source` começa com `purchase-list:` (recebimentos de
    compras) não podem ser estornados individualmente; a mensagem orienta
    usar o fluxo de estoque em vez do estorno direto.
  - Como o histórico é preservado, componentes com qualquer movimentação
    registrada continuam bloqueados para exclusão no catálogo.
  - A API expõe as mesmas regras e mensagens em
    `POST /api/v1/stock/balance-delete`, `/stock/lot-delete` e
    `/stock/movement-delete`.
- **Resultado esperado:** Saldo/lote zerado removido ou movimentação original
  preservada com movimentação compensatória vinculada e mensagem de
  confirmação do domínio.
- **Interfaces:** CLI (`stock-balance-delete`, `stock-lot-delete`,
  `stock-movement-delete`), TUI (`D` saldo e `L` lote na tela Estoque; `D`
  movimento na tela Movimentação + confirmação), Web
  (`/stock/balance-delete`, `/stock/lot-delete`, `/stock/movement-delete`),
  API (`POST /api/v1/stock/balance-delete`, `/stock/lot-delete`,
  `/stock/movement-delete`).

---

## 4. Placas, revisões e BOM

### UC-BOM-01 — Criar placa e revisão

- **Ator:** Operador.
- **Pré-condições:** Banco inicializado.
- **Fluxo principal:**
  1. Criar placa com nome e descrição opcional via `board create`, TUI
     (`3` → `A` → Criar placa) ou Web (`/boards/add`).
  2. Opcionalmente editar nome/descrição da placa e nome/arquivo de origem da
     revisão via `board update --board NOME [--name NOVO] [--revision REV]
     [--revision-name NOVA] [--description DESC] [--source-file ARQUIVO]`, na
     TUI ou na Web.
  3. Importar uma BOM em uma revisão nomeada; a revisão é criada se não
     existir.
- **Regras e limitações:**
  - Nome de placa é usado como referência; a importação aceita placa explícita
    ou infere do nome do arquivo.
  - A CLI (`board update`), a TUI (ação Editar), a Web (`/boards/update`) e a
    API (`POST /api/v1/boards/update`) editam nome/descrição da placa e
    nome/arquivo de origem da revisão via `bom::update_board`, que valida
    unicidade e imutabilidade da revisão quando já usada por compras/montagens.
  - A exclusão de revisão/placa é tratada em UC-BOM-06.
- **Resultado esperado:** Placa e/ou revisão disponíveis para importação de BOM
  e montagem.
- **Interfaces:** CLI (`board create`, `board update`), TUI (`3` → `A` → Criar
  placa ou `E` para editar), Web (`/boards/add`, `/boards/update`), API
  (`POST /api/v1/boards`, `/boards/update`).

### UC-BOM-02 — Importar BOM CSV do KiCad

- **Ator:** Operador.
- **Pré-condições:** Arquivo CSV de BOM exportado do KiCad; revisão informada.
- **Fluxo principal:**
  1. Executar `bom import --file BOM.csv --revision A` (com `--board` opcional)
     ou usar a importação de BOM na TUI/Web.
  2. Se a placa não for informada, deduzir do nome do arquivo, removendo
     sufixos `-bom` ou `_bom` (por exemplo, `nanolink-bom.csv` → `nanolink`).
  3. O sistema cria placa/revisão se não existirem, substitui as linhas da
     revisão e associa cada linha a um componente do catálogo quando possível.
- **Regras e limitações:**
  - Cabeçalhos reconhecidos incluem `Reference`/`References`,
    `Quantity`/`Qty`, `DNP`/`Do Not Populate`, `MPN`/`Manufacturer Part Number`,
    `Company Part Number`, `Part Number`, `Value`, `Description`/`Comment`.
  - Referências múltiplas na mesma linha são separadas por vírgula, ponto e
    vírgula, espaço ou quebra de linha; a quantidade é dividida entre elas
    quando aplicável, e o padrão é 1 por referência.
  - `DNP`/`DNP=1/true/yes/y` marca a linha como não populada.
  - Componente não encontrado no catálogo deixa a linha com `part_id` nulo e
    identificador textual; a BOM ainda é importada.
  - Revisão já associada a lista de compras ou ordem de montagem é imutável
    para nova importação e para edição/exclusão de linhas da BOM; apenas o
    vínculo de linha órfã a componente (`bom line-link`) continua permitido
    (ver UC-BOM-04).
  - A Web aceita formulário de upload de arquivo CSV/XML, com placa e revisão.
- **Resultado esperado:** Linhas da BOM gravadas e mensagem com a quantidade
  importada.
- **Interfaces:** CLI (`bom import`), TUI (`3` → `A` → Incluir BOM CSV), Web
  (`/boards` → `/bom/import` ou `/bom/import-upload`), API
  (`POST /api/v1/boms/import`).

### UC-BOM-03 — Importar BOM XML do KiCad

- **Ator:** Operador.
- **Pré-condições:** Arquivo XML de BOM do KiCad; revisão informada.
- **Fluxo principal:**
  1. Executar `bom import-xml --file BOM.xml --revision A` (com `--board`
     opcional) ou usar a importação XML na TUI/Web.
  2. O sistema lê elementos `<comp ref="...">` e campos internos, como MPN,
     Value e DNP, cria placa/revisão e grava as linhas.
- **Regras e limitações:**
  - XML sem componentes é rejeitado.
  - A mesma regra de imutabilidade de revisão após uso se aplica.
  - Placa é inferida do nome do arquivo quando não informada.
- **Resultado esperado:** Linhas da BOM importadas e mensagem com o total.
- **Interfaces:** CLI (`bom import-xml`), TUI (`3` → `A` → Incluir BOM XML),
  Web (`/bom/import-xml` ou `/bom/import-xml-upload`), API
  (`POST /api/v1/boms/import-xml`).

### UC-BOM-04 — Consultar conteúdo da BOM, manter linhas e adicionar substitutos

- **Ator:** Operador.
- **Pré-condições:** Placa/revisão com BOM importada.
- **Fluxo principal:**
  1. Consultar linhas com `bom contents --board PLACA --revision REV` ou pela
     tela Placas/BOMs na TUI/Web.
  2. Visualizar componentes, referências, quantidade, DNP, perda esperada e
     substitutos aprovados.
  3. Editar uma linha com `bom line-update --line ID` e ao menos uma opção
     (`--identifier`, `--description`, `--quantity`, `--dnp`,
     `--expected-loss`), na TUI (detalhe da BOM, tecla `E`) ou na Web
     (`/bom/line-update`).
  4. Excluir uma linha com `bom line-delete --line ID`, na TUI (detalhe da BOM,
     tecla `D` com confirmação) ou na Web (`/bom/line-delete`).
  5. Vincular uma linha sem `part_id` a um componente do catálogo com `bom
     line-link --line ID --part COMPONENTE`, na TUI (detalhe da BOM, tecla
     `L`) ou na Web (`/bom/line-link`).
  6. Adicionar substituto a uma linha via `bom substitute-add --line ID --part
     COMPONENTE` (nota opcional), na TUI (detalhe da BOM, tecla `S`) ou na Web
     (`/bom/substitute`).
- **Regras e limitações:**
  - O substituto deve ser um componente do catálogo e é vinculado à linha da
    BOM.
  - Substitutos aparecem nas linhas de compras relacionadas para orientar a
    aquisição.
  - Editar ou excluir linha exige revisão editável (sem listas de compras ou
    ordens de montagem associadas); `line-update` exige ao menos um campo,
    quantidade maior que zero e perda esperada finita não negativa; alterar o
    identificador tenta revincular `part_id` no catálogo automaticamente.
  - Excluir a linha remove também seus substitutos.
  - `line-link` exige componente existente no catálogo, atualiza `part_id` da
    linha e propaga o vínculo para `purchase_lines` com `part_id` nulo e mesmo
    identificador nas listas da mesma revisão; diferente de editar/excluir, é
    permitido em revisão imutável para resolver linhas órfãs.
  - Na Web, a tabela de detalhe da BOM oferece os formulários de edição,
    vínculo e exclusão por linha; na TUI, o detalhe usa `E`/`D`/`L`/`S`.
- **Resultado esperado:** Conteúdo exibido, linha atualizada/excluída/vinculada
  e substituto associado conforme a operação.
- **Interfaces:** CLI (`bom contents`, `bom line-update`, `bom line-delete`,
  `bom line-link`, `bom substitute-add`), TUI (`3`, `V`/detalhe; `E` editar,
  `D` excluir linha, `L` vincular, `S` substituto), Web (`/boards`,
  `/bom/line-update`, `/bom/line-delete`, `/bom/line-link`,
  `/bom/substitute`), API (`GET /api/v1/boms/contents`,
  `POST /api/v1/boms/lines/update`, `/boms/lines/delete`,
  `/boms/lines/link`, `/boms/substitutes`).

### UC-BOM-05 — Verificar disponibilidade e estimar custo da BOM

- **Ator:** Operador / comprador.
- **Pré-condições:** BOM importada.
- **Fluxo principal:**
  1. Executar `bom check --board PLACA --revision REV` ou abrir a verificação
     na TUI/Web.
  2. Executar `bom report --board PLACA --revision REV` ou abrir o relatório na
     TUI/Web.
- **Regras e limitações:**
  - `check` considera quantidade + perda esperada das linhas não-DNP e calcula
    `missing` e `buildable` (arredondado para baixo); a disponibilidade soma o
    saldo dos componentes substitutos aprovados vinculados à linha.
  - A geração de lista de compras (`purchase-list`/`prepare`), o planejamento
    (`build plan`), a reserva (`build reserve`/`prepare`) e o consumo da
    montagem usam a mesma visão de disponibilidade com substitutos aprovados.
    A alocação tenta primeiro o componente original e depois os substitutos
    aprovados (em ordem de `part_id`), sem contar duas vezes a mesma partícula
    de estoque entre linhas.
  - Linhas sem componente vinculado no catálogo aparecem como faltantes.
  - `report` calcula custo estimado por identificador usando custo médio dos
    lotes em estoque; BOM vazia gera erro.
  - `bom purchase-list` gera lista para quantidade 1; a preparação de montagem
    permite quantidade maior.
- **Resultado esperado:** Linhas com faltas e quantidade montável, ou relatório
  de custo com total.
- **Interfaces:** CLI (`bom check`, `bom report`), TUI (`3` → `K` Verificar ou
  `R` Relatório), Web (`/bom/check`, `/reports/bom`), API
  (`GET /api/v1/boms/check`, `GET /api/v1/boms/report`).

### UC-BOM-06 — Excluir placa ou revisão

- **Ator:** Operador.
- **Pré-condições:** Placa/revisão existente e sem execuções que impeçam a
  exclusão.
- **Fluxo principal:**
  1. Executar `board delete --name PLACA --revision REV` ou usar a ação Deletar
     na tela Placas da TUI e confirmar.
  2. O sistema valida ordens de montagem e listas de compras da revisão.
  3. Se elegível, remove ordens não executadas, listas `waiting` sem
     recebimentos, a revisão e a placa (se não restarem revisões).
- **Regras e limitações:**
  - Bloqueia se houver ordem `in_progress`, `completed` ou com quantidade
    consumida.
  - Bloqueia se houver lista de compras executada ou com recebimentos.
  - Se a placa possuir outras revisões, apenas a revisão informada é removida;
    a placa permanece.
  - A exclusão de linhas individuais da BOM é tratada em UC-BOM-04 e também é
    bloqueada em revisões imutáveis.
  - A Web (`/boards/delete` e tabela de placas) e a API
    (`POST /api/v1/boards/delete`) expõem a mesma exclusão e mensagens do
    domínio, incluindo a remoção da placa quando informado `revision: "-"`.
- **Resultado esperado:** Revisão (e eventualmente a placa) removida, com
  mensagem de confirmação.
- **Interfaces:** CLI (`board delete`), TUI (`3` → `D` Deletar +
  confirmação), Web (`/boards/delete`), API (`POST /api/v1/boards/delete`).

---

## 5. Compras e recebimento

### UC-COM-01 — Gerar lista de compras a partir da BOM

- **Ator:** Operador / comprador.
- **Pré-condições:** Placa/revisão com BOM importada; pode haver falta de
  estoque.
- **Fluxo principal:**
  1. Executar `bom purchase-list --board PLACA --revision REV` (quantidade 1)
     ou gerar pela TUI/Web/ação de preparar montagem.
  2. O sistema calcula necessidade e disponibilidade por componente não-DNP.
  3. Se houver falta, cria uma lista `waiting` com linhas de componentes e
     quantidades necessária, disponível, faltante e recebida.
- **Regras e limitações:**
  - Se o estoque for suficiente para a quantidade solicitada, nenhuma lista é
    criada (`No purchase list needed`).
  - A preparação de montagem (`build prepare`) cria a lista vinculada à ordem
    somente quando falta componente.
  - Substitutos aprovados aparecem na visualização da linha de compra.
- **Resultado esperado:** Lista de compras `waiting` criada ou mensagem de que
  não há necessidade.
- **Interfaces:** CLI (`bom purchase-list`), TUI (`L` na tela Placas/BOMs ou
  wizard), Web (`/bom/purchase-list`), API
  (`POST /api/v1/boms/purchase-lists`).

### UC-COM-02 — Criar lista de compras manual

- **Ator:** Comprador.
- **Pré-condições:** Componente existente no catálogo.
- **Fluxo principal:**
  1. Informar componente, quantidade e motivo opcional.
  2. Executar `bom purchase-manual --part COMPONENTE --quantity QTD` ou usar a
     ação equivalente na TUI/Web.
- **Regras e limitações:**
  - A lista é criada em uma placa/revisão interna de compras manuais, oculta da
    listagem normal de placas.
  - A quantidade deve ser maior que zero.
  - O motivo padrão é `manual`.
- **Resultado esperado:** Lista manual `waiting` criada com uma linha.
- **Interfaces:** CLI (`bom purchase-manual`), TUI (`A` → Compra manual na
  tela Movimentação, wizard ou `:`), Web (`/purchase/manual`), API
  (`POST /api/v1/purchases/manual`).

### UC-COM-03 — Consultar linhas pendentes de compra

- **Ator:** Comprador / operador.
- **Pré-condições:** Lista de compras existente.
- **Fluxo principal:**
  1. Executar `bom purchase-show --list ID` ou abrir a lista na tela
     Movimentação/TUI ou Web.
  2. Visualizar estado (`waiting`/`executed`) e linhas com falta
     (`received_quantity < missing_quantity`), incluindo componente, código da
     empresa, substituto, quantidades e motivo.
- **Regras e limitações:**
  - `purchase-show` lista apenas linhas ainda não totalmente recebidas; quando
    não há faltas, retorna estado da lista e `No missing components`.
  - Lista inexistente gera erro.
  - Na Web, a página `/bom/purchase-list` exibe o status e os controles para
    alterar status e excluir listas `waiting`; linhas cuja BOM não tem
    componente cadastrado (`part_id` nulo) exibem um formulário para vincular
    o componente (`POST /bom/purchase-line-link`) diretamente na página, sem
    depender de `/boards`.
  - Ao vincular uma linha órfã, o `part_id` é gravado na linha de compra e
    propagado para as demais linhas órfãs da mesma revisão/identificador e para
    as linhas de BOM órfãs correspondentes; o vínculo é permitido mesmo em
    revisão imutável, assim como `bom line-link`. Linhas já vinculadas passam a
    exibir o formulário de recebimento no lugar do formulário de vínculo.
- **Resultado esperado:** Linhas pendentes e estado atual da lista.
- **Interfaces:** CLI (`bom purchase-show`), TUI (tela Movimentação → `V`/
  detalhe; tela Montagens → `v` para a lista vinculada à ordem), Web
  (`/bom/purchase-list?list_id=...`), API
  (`GET /api/v1/purchases/show?list_id=...`).

### UC-COM-04 — Editar quantidade e status da lista de compras

- **Ator:** Comprador / operador.
- **Pré-condições:** Lista existente; edição de linha exige lista `waiting`.
- **Fluxo principal:**
  1. Editar quantidade requerida de uma linha via
     `bom purchase-line-update --list ID --line ID --quantity QTD`, na TUI
     (edição da linha) ou na Web.
  2. Opcionalmente alterar o estado da lista entre `waiting` e `executed` via
     `bom purchase-status --list ID --status STATUS`, na TUI (tela
     Movimentação → Editar) ou na Web (`/bom/purchase-status`).
- **Regras e limitações:**
  - A quantidade requerida não pode ser menor que a quantidade já recebida.
  - Após editar a linha, a `missing_quantity` é recalculada, mas o estado da
    lista não é alterado automaticamente: `waiting` e `executed` continuam
    sendo uma decisão manual independente dos recebimentos.
  - Lista `executed` não pode ter linhas editadas.
  - A exclusão de listas `waiting` é tratada em UC-COM-06.
  - Na TUI, a alteração de status da lista de compras fica na tela
    Movimentação (não em Montagens; nesta, `E` altera o status da ordem de
    montagem); na Web, fica em `/movements` e também na página
    `/bom/purchase-list`, que retorna à própria lista após atualizar.
- **Resultado esperado:** Linha/estado atualizado e exibido nas consultas.
- **Interfaces:** edição de linha: CLI (`bom purchase-line-update`), TUI, Web
  (`/bom/purchase-line/update`), API (`POST /api/v1/purchases/lines/update`);
  status: CLI (`bom purchase-status`), TUI, Web (`/bom/purchase-status`), API
  (`POST /api/v1/purchases/status`).

### UC-COM-05 — Receber compra no estoque

- **Ator:** Comprador / operador.
- **Pré-condições:** Lista com linha pendente vinculada a componente do
  catálogo.
- **Fluxo principal:**
  1. Informar lista, componente, quantidade, local e opcionalmente lote e custo
     unitário.
  2. Executar `bom receive --list ID --part COMPONENTE --quantity QTD
     --location LOCAL` (ou pela TUI/Web).
  3. O sistema registra o recebimento, adiciona a entrada no estoque e soma a
     quantidade recebida na linha, sem alterar o estado manual da lista.
- **Regras e limitações:**
  - A quantidade não pode exceder o faltante da linha (`missing - received`).
  - A linha precisa ter componente vinculado no catálogo.
  - Cada recebimento gera lote e movimentação de estoque com origem
    `purchase-list:ID` e registro em `purchase_receipts`.
  - O status da lista (`waiting`/`executed`) só muda pela ação manual de
    status; receber todos os itens não marca a lista como `executed`.
  - A Web exibe a mensagem detalhada do domínio com link de retorno para
    `/bom/purchase-list?list_id=...`.
- **Resultado esperado:** Estoque incrementado, linha atualizada e estado
  manual da lista preservado.
- **Interfaces:** CLI (`bom receive`), TUI (`A` → Chegada de compra em
  Movimentação ou `n` em Montagens para a lista vinculada), Web
  (`/bom/receive`), API (`POST /api/v1/purchases/receive`).

### UC-COM-06 — Excluir lista de compras

- **Ator:** Comprador / operador.
- **Pré-condições:** Lista existente, estado `waiting` e sem recebimentos.
- **Fluxo principal:**
  1. Executar `bom purchase-delete --list ID`; ou na tela Movimentação da TUI,
     selecionar a lista e usar Deletar (`D`) e confirmar; ou na Web, usar o
     botão Excluir exibido para listas `waiting` em `/movements` ou na própria
     página `/bom/purchase-list?list_id=...`.
- **Regras e limitações:**
  - Lista `executed` não pode ser excluída.
  - Lista `waiting` que já possua qualquer recebimento também não pode ser
    excluída.
  - A TUI solicita confirmação antes de excluir a lista. Na Web, a exclusão
    pela página da lista retorna à tela de movimentação após remover a lista.
- **Resultado esperado:** Lista e suas linhas removidas.
- **Interfaces:** CLI (`bom purchase-delete`), TUI (tela Movimentação → `D`
  Deletar + confirmação), Web (`/bom/purchase-delete`), API
  (`POST /api/v1/purchases/delete`).

---

## 6. Montagens

### UC-MON-01 — Planejar quantidade montável

- **Ator:** Operador.
- **Pré-condições:** Placa/revisão com BOM importada.
- **Fluxo principal:**
  1. Executar `build plan --board PLACA --revision REV` ou consultar a
     disponibilidade na TUI/Web.
- **Regras e limitações:**
  - Calcula, por componente não-DNP, a necessidade `(installed + expected_loss)
    × quantidade` e retorna o maior número inteiro de placas montáveis com o
    estoque disponível, considerando também os substitutos aprovados vinculados
    às linhas da BOM.
  - A disponibilidade é alocada de forma gulosa (original primeiro, depois
    substitutos aprovados em ordem de `part_id`), evitando contabilizar o mesmo
    saldo para requisitos diferentes.
  - BOM sem componentes ou sem estoque resulta em `buildable=0`.
- **Resultado esperado:** Quantidade montável informada para placa/revisão.
- **Interfaces:** CLI (`build plan`), TUI (`B` Planejar na tela Montagens;
  wizard com placa e revisão), Web (`/build/plan` e tela de montagens), API
  (`GET /api/v1/builds/plan?board=...&revision=...`).

### UC-MON-02 — Preparar montagem (reservar ou comprar)

- **Ator:** Operador.
- **Pré-condições:** Placa/revisão existente; quantidade maior que zero.
- **Fluxo principal:**
  1. Executar `build prepare --board PLACA --revision REV --quantity QTD` ou
     usar a ação Preparar na TUI/Web.
  2. Se o estoque disponível atende a quantidade, o sistema cria uma ordem
     `reserved` e reserva os componentes.
  3. Caso contrário, cria uma ordem `planned` e uma única lista de compras
     vinculada (`build_order_id`) para as faltas.
- **Regras e limitações:**
  - A necessidade inclui perda esperada e ignora linhas DNP.
  - A reserva considera o componente original e os substitutos aprovados da
    linha (original primeiro, depois substitutos em ordem de `part_id`) e
    distribui o estoque entre locais por ordem de `location_id`, reduzindo
    `available` e aumentando `reserved`.
  - Lista de compras só é criada quando existe falta real; não é criada apenas
    por iniciar a montagem.
  - A versão Web de preparação exibe a mensagem detalhada do domínio na
    página de retorno de `/builds`.
- **Resultado esperado:** Ordem `reserved` com reservas ou ordem `planned` com
  lista de compras vinculada.
- **Interfaces:** CLI (`build prepare`), TUI (`A` Nova/Preparar ou `P`
  Preparar na tela Montagens), Web (`/build/prepare`), API
  (`POST /api/v1/builds/prepare`).

### UC-MON-03 — Reservar estoque para uma montagem

- **Ator:** Operador.
- **Pré-condições:** Estoque disponível suficiente para toda a BOM e perda
  esperada na quantidade solicitada.
- **Fluxo principal:**
  1. Executar `build reserve --board PLACA --revision REV --quantity QTD` ou
     usar a ação Reservar na TUI/Web/API.
- **Regras e limitações:**
  - Diferencia-se de `prepare`: se faltar estoque, falha com mensagem indicando
    componente, quantidade solicitada e disponível; não cria ordem `planned`
    nem lista de compras.
  - Cria ordem `reserved` e reservas por componente/local, podendo reservar
    substitutos aprovados quando o componente original não cobre a necessidade.
- **Resultado esperado:** Reserva confirmada e ordem criada.
- **Interfaces:** CLI (`build reserve`), TUI (`R` Reservar na tela
  Montagens), Web (`/build/reserve`), API (`POST /api/v1/builds/reserve`).

### UC-MON-04 — Consumir componentes e concluir montagem

- **Ator:** Operador.
- **Pré-condições:** Ordem `reserved` ou `in_progress` com reservas suficientes.
- **Fluxo principal:**
  1. Executar `build consume --order ID --quantity QTD` ou usar a ação Consumir
     na TUI/Web/API.
  2. Opcionalmente informar componente e localização da placa montada para
     dar entrada no estoque ao consumir.
  3. O sistema consome reservas de cada componente (incluindo perda esperada),
     usando o componente original e, se necessário, substitutos aprovados, baixa
     lotes/saldos, registra movimentações e consumos por componente efetivamente
     consumido e atualiza o estado da ordem.
- **Regras e limitações:**
  - A quantidade consumida não pode exceder a planejada.
  - Consumos parciais deixam a ordem `in_progress`; ao atingir o planejado, a
    ordem fica `completed`.
  - O componente da placa montada e o local de saída devem ser informados
    juntos (ambos ou nenhum).
  - A saída da placa montada gera uma entrada de estoque com origem
    `build-order:ID`.
  - A CLI aceita `--output-part` e `--output-location`; o wizard da TUI coleta
    ID da ordem, quantidade, placa montada e local da placa (os dois últimos
    opcionais). A Web (`/build/consume`) e a API usam os mesmos campos
    `output_part`/`output_location`.
- **Resultado esperado:** Consumos registrados, estoque baixado, estado da ordem
  atualizado e placa montada adicionada (quando informada).
- **Interfaces:** CLI (`build consume --output-part --output-location`), TUI
  (`C` Consumir na tela Montagens), Web (`/build/consume`), API
  (`POST /api/v1/builds/consume`).

### UC-MON-05 — Registrar perda de montagem

- **Ator:** Operador.
- **Pré-condições:** Ordem de montagem existente; componente pertencente à BOM
  da ordem; reserva disponível.
- **Fluxo principal:**
  1. Executar `build loss --order ID --part COMPONENTE --quantity QTD --reason
     MOTIVO` ou usar a ação Perda na TUI/Web/API.
  2. O sistema valida que o componente está na BOM, consome a reserva
     correspondente e registra o consumo como perda com motivo.
- **Regras e limitações:**
  - Componente fora da BOM da ordem (nem como original nem como substituto
    aprovado com demanda) é rejeitado.
  - A perda consome reservas existentes do componente; se não houver reserva
    suficiente, falha.
  - A perda registrada reduz a demanda remanescente da ordem para fins de
    conclusão manual: perdas já registradas são consideradas consumo do
    componente, então uma perda sem reposição de reserva não impede a conclusão
    manual se a demais reserva cobrir a necessidade restante.
  - Na TUI, a lista de componentes permitidos é obtida da BOM da ordem; o
    motivo é obrigatório.
- **Resultado esperado:** Perda registrada no histórico de consumos da montagem.
- **Interfaces:** CLI (`build loss`), TUI (`L` Perda na tela Montagens ou
  opção `perda` no status), Web (`/build/loss`), API
  (`POST /api/v1/builds/loss`).

### UC-MON-06 — Alterar status da montagem manualmente

- **Ator:** Operador.
- **Pré-condições:** Ordem existente.
- **Fluxo principal:**
  1. Executar `build status --order ID --status STATUS`; ou na tela Montagens
     da TUI, selecionar a ordem e usar Editar status; ou na Web, usar o
     seletor de status da tabela de montagens; ou chamar
     `POST /api/v1/builds/status`.
  2. Escolher um estado: `planned`, `reserved`, `in_progress`, `completed`,
     `cancelled` ou, na TUI, a opção especial `perda` (que abre o fluxo de
     perda).
- **Regras e limitações:**
  - Transições manuais aceitas: `planned` → `reserved` (valida estoque e cria
    reservas reais), `reserved` → `in_progress`, `reserved` → `completed` e
    `in_progress` → `completed`; repetir o estado atual é idempotente.
    `completed` e `cancelled` são terminais e saltos/regressões (por exemplo
    `planned` → `in_progress`/`completed` ou `reserved` → `planned`) são
    rejeitados.
  - Ao escolher `cancelled`, o sistema delega para o fluxo de cancelamento
    (planejada apenas muda status; reservadas/em andamento liberam reservas;
    concluída é rejeitada).
  - Ao mudar para `completed`, o sistema calcula a demanda remanescente de
    cada componente não-DNP (original ou substituto aprovado), descontando as
    perdas manuais já registradas contra a ordem, e exige que as reservas
    pendentes cubram exatamente essa demanda, sem reservas extras; os
    saldos/lotes reservados devem estar disponíveis. As reservas são consumidas
    uma única vez, os consumos restantes são registrados e `quantity_consumed`
    passa a igualar `quantity_planned`. Ordens `planned` precisam passar por
    `reserved` antes de consumir/concluir.
  - Disponível em CLI, TUI, Web e API com as mesmas validações de domínio.
- **Resultado esperado:** Status da ordem atualizado e reservas/consumo
  ajustados quando `completed`/`cancelled`.
- **Interfaces:** CLI (`build status`), TUI (`E` Editar status na tela
  Montagens), Web (`/build/status`), API (`POST /api/v1/builds/status`).

### UC-MON-07 — Cancelar montagem e liberar reservas

- **Ator:** Operador.
- **Pré-condições:** Ordem `planned`, `reserved` ou `in_progress`.
- **Fluxo principal:**
  1. Executar `build cancel --order ID` ou usar a ação Cancelar na TUI/Web/API.
  2. O sistema marca a ordem como `cancelled` e, quando houver reservas
     remanescentes, libera-as de volta ao disponível.
- **Regras e limitações:**
  - Ordem `completed` não pode ser cancelada; ordem `cancelled` é idempotente
    quando chamada pela transição de status da TUI.
  - `build cancel` (CLI), `/build/cancel` (Web) e `/api/v1/builds/cancel` (API)
    aceitam ordens `planned`, `reserved` e `in_progress`; ordens `planned`
    apenas têm o status alterado para `cancelled`.
  - Reservas já consumidas não são devolvidas.
- **Resultado esperado:** Ordem `cancelled` e reservas remanescentes liberadas
  quando houver.
- **Interfaces:** CLI (`build cancel`), TUI (`X` Cancelar com confirmação/
  `E` Editar status), Web (`/build/cancel`), API
  (`POST /api/v1/builds/cancel`).

### UC-MON-08 — Excluir montagem não executada

- **Ator:** Operador.
- **Pré-condições:** Ordem não executada (`planned`, `reserved` ou `cancelled`)
  e sem consumo.
- **Fluxo principal:**
  1. Executar `build delete --order ID` ou usar a ação Deletar na tela
     Montagens da TUI.
  2. O sistema valida o estado e as listas vinculadas, libera reservas
     remanescentes, remove listas de compras vinculadas elegíveis e apaga a
     ordem.
- **Regras e limitações:**
  - Bloqueia ordens `in_progress`/`completed` ou com `quantity_consumed > 0`.
  - Bloqueia se a ordem tiver lista vinculada executada ou com recebimentos.
  - Listas `waiting` sem recebimentos são removidas junto com a ordem.
  - A Web (`/build/delete` e tabela de montagens) e a API
    (`POST /api/v1/builds/delete`) expõem a mesma exclusão e mensagens do
    domínio.
- **Resultado esperado:** Ordem (e lista vinculada elegível) removida; reservas
  liberadas.
- **Interfaces:** CLI (`build delete`), TUI (`D` Deletar com confirmação na
  tela Montagens), Web (`/build/delete`), API (`POST /api/v1/builds/delete`).

### UC-MON-09 — Visualizar e relatar montagens

- **Ator:** Operador / administrador.
- **Pré-condições:** Banco com ou sem ordens.
- **Fluxo principal:**
  1. Executar `build report` ou abrir o relatório de montagem na TUI/Web.
  2. Na TUI, selecionar uma ordem e usar Visualizar (`V`) para abrir a BOM da
     placa/revisão correspondente.
- **Regras e limitações:**
  - O relatório lista ID, placa, revisão, status, planejado, consumido,
    instalado, perdido, vínculo de lista de compras e custo estimado.
  - Custo usa movimentações de consumo (`build-consumption`) e custo unitário.
  - Visualizar BOM na tela Montagens apenas exibe a BOM; a edição de BOM ocorre
    na tela Placas, respeitando imutabilidade.
  - A tela Web `/reports/build` renderiza todas as ordens e as dez colunas do
    relatório, inclusive a lista de compras, sem descartar a primeira linha.
- **Resultado esperado:** Tabela/relatório de ordens e visualização da BOM.
- **Interfaces:** CLI (`build report`), TUI (`T` Relatório e `V` Visualizar
  BOM na tela Montagens), Web (`/reports/build`, `/builds`, `/build/plan`),
  API (`GET /api/v1/builds/report`).

---

## 7. Visões consolidadas e relatórios

### UC-REL-01 — Acompanhar movimentações e listas de compras

- **Ator:** Operador / comprador.
- **Pré-condições:** Banco inicializado.
- **Fluxo principal:**
  1. Na TUI, abrir a tela Movimentação (`5`) para ver o feed consolidado de
     compras, recebimentos, saídas, transferências e consumos.
  2. Na Web, abrir `/movements` para a mesma visão em tabela, filtrando por
     busca (`search`) e tipo (`type`), com ações de visualizar lista, alterar
     status e excluir listas `waiting`. Na API, consultar
     `GET /api/v1/movements` com os mesmos filtros.
- **Regras e limitações:**
  - O feed marca listas de compras com estado `waiting`/`executed` e origem
    `purchase-list:ID` para recebimentos.
  - Na Web, `search` cobre campos do componente (mesmos critérios do catálogo,
    incluindo symbol), local de origem/destino, motivo, origem/`source`, tipo e
    dados da lista de compras (placa, revisão, status e ID); `type` aceita
    `purchase`, `receipt`, `issue`, `transfer` e `build-consumption`. A Web e a
    API paginam com `page`/`page_size` (padrão 25, faixa 1..=100), preservando
    filtros na Web e retornando envelope `{items, page, page_size, total,
    total_pages}` na API.
  - Na TUI, a linha selecionada permite Visualizar a lista, Editar status
    (somente compras) e Deletar (listas de compras `waiting` com confirmação;
    movimentos de estoque `receipt`/`issue`/`transfer` com confirmação, exceto
    recebimentos vinculados a lista de compras, que são bloqueados).
  - A tela Montagens também exibe a coluna de lista vinculada; nela, `n`
    recebe e `v` visualiza a lista vinculada à ordem selecionada (com mensagem
    clara quando a ordem não possui lista).
- **Resultado esperado:** Visão única e cronológica do fluxo de materiais e
  compras.
- **Interfaces:** CLI — (há comandos específicos `stock-history`,
  `bom purchase-show`), TUI (`5`), Web (`/movements`), API
  (`GET /api/v1/movements`).

### UC-REL-02 — Obter relatórios e exportações para conferência

- **Ator:** Operador / administrador.
- **Pré-condições:** Dados existentes no banco para os relatórios desejados.
- **Fluxo principal:**
  1. Consultar relatório de estoque, relatório de BOM e relatório de montagem.
  2. Exportar JSON completo, CSV de componentes ou CSV de estoque conforme
     UC-ADM-03.
- **Regras e limitações:**
  - Relatórios são textos/tabelas gerados sob demanda; não há persistência de
    relatórios.
  - Exportação JSON é a única carga completa de dados em arquivo único; para
    recuperação de banco, usar backup/restore.
- **Resultado esperado:** Dados consistentes para auditoria e conferência.
- **Interfaces:** CLI (`stock-report`, `bom report`, `build report`, `export`),
  TUI (atalhos e `:`), Web (`/reports/stock`, `/reports/bom`, `/reports/build`,
  `/export`), API (`GET /api/v1/reports/stock`, `/boms/report`,
  `/builds/report`; `POST /api/v1/export`, `/backup`, `/restore`).

---

## 8. Matriz de disponibilidade por interface

Legenda: ✅ disponível; ⚠️ parcial/condicionado; — não disponível diretamente.
Na TUI, `:` permite executar comandos CLI (exceto `tui`), ampliando a cobertura
de operações que têm comando CLI.

| Capacidade | CLI | TUI | Web | API |
|---|---:|---:|---:|---:|
| Inicializar/diagnosticar banco | ✅ `init`/`doctor` | — | ⚠️ `daemon`/`serve` inicializam | — |
| Iniciar TUI/servidor/idioma | ✅ | — | — | — |
| Operar UI Web (tabelas, botões, atalhos, tema, modais) | — | — | ✅ todas as telas; ações em botões | — |
| Cadastrar/editar componente | ✅ | ✅ | ✅ | ✅ |
| Importar/exportar catálogo CSV | ✅ | ✅ | ✅ | ✅ |
| Buscar/listar/visualizar componente | ✅ | ✅ | ✅ `/parts?search=` paginado e detalhe | ✅ `GET /api/v1/parts?search=&page=&page_size=` com critérios amplos |
| Aliases/tags/parâmetros/referências (adicionar/editar/excluir) | ✅ | ✅ | ✅ | ✅ |
| Consulta online a distribuidores | ✅ `part-lookup`, `part-enrich` | ✅ | ✅ `/parts/lookup` + revisão `/parts/enrich` | ✅ `GET /api/v1/distributors/lookup`, `POST /api/v1/parts/enrich` |
| Excluir componente | ✅ `part-delete` | ✅ `D` + confirmação | ✅ `/parts/delete` | ✅ `/api/v1/parts/delete` |
| Entrada/saída/transferência de estoque | ✅ | ✅ | ✅ custo/motivo opcionais | ✅ |
| Importar estoque CSV/XML | ✅ | ✅ | ✅ `/stock/import*` | ✅ `/api/v1/stock/import` |
| Consultar saldos/histórico/movimentos | ✅ | ✅ | ✅ busca em `/stock` e filtros/paginação em `/movements` | ✅ `stock?search=` e `movements?search=&type=` paginados, `stock/history` |
| Relatório de estoque | ✅ | ✅ | ✅ | ✅ |
| Conciliação de estoque | ✅ | ✅ | ✅ | ✅ |
| Excluir estoque/estornar movimentação | ✅ `stock-balance-delete`, `stock-lot-delete`, `stock-movement-delete` | ✅ `D` saldo/`L` lote em Estoque e `D` em Movimentação | ✅ `/stock/balance-delete`, `/stock/lot-delete`, `/stock/movement-delete` | ✅ |
| Criar placa/revisão | ✅ | ✅ | ✅ | ✅ |
| Editar placa/revisão | ✅ `board update` | ✅ via `bom::update_board` | ✅ `/boards/update` | ✅ `/api/v1/boards/update` |
| Importar BOM CSV/XML | ✅ | ✅ | ✅ | ✅ |
| Excluir placa/revisão | ✅ | ✅ | ✅ `/boards/delete` | ✅ `/api/v1/boards/delete` |
| Editar/excluir linha da BOM | ✅ `bom line-update`, `bom line-delete` | ✅ `E`/`D` no detalhe da BOM | ✅ `/bom/line-update`, `/bom/line-delete` | ✅ |
| Vincular linha da BOM a componente | ✅ `bom line-link` | ✅ `L` no detalhe da BOM | ✅ `/bom/line-link` | ✅ |
| Consultar BOM/substitutos | ✅ | ✅ | ✅ | ✅ |
| Verificar/relatar BOM | ✅ | ✅ | ✅ | ✅ |
| Gerar lista de compras (BOM) | ✅ | ✅ | ✅ | ✅ |
| Criar lista manual | ✅ | ✅ | ✅ | ✅ |
| Consultar linhas da lista | ✅ | ✅ | ✅ | ✅ |
| Editar linha da lista | ✅ | ✅ | ✅ | ✅ |
| Alterar status da lista | ✅ `bom purchase-status` | ✅ | ✅ | ✅ |
| Receber compra no estoque | ✅ | ✅ | ✅ | ✅ |
| Excluir lista `waiting` sem recebimento | ✅ `bom purchase-delete` | ✅ | ✅ | ✅ |
| Planejar montagem | ✅ | ✅ | ✅ | ✅ |
| Preparar montagem (reservar/comprar) | ✅ | ✅ | ✅ | ✅ |
| Reservar estoque | ✅ | ✅ | ✅ | ✅ |
| Consumir/concluir montagem | ✅ | ✅ | ✅ | ✅ |
| Placa montada no estoque ao consumir | ✅ | ✅ | ✅ | ✅ |
| Registrar perda | ✅ | ✅ | ✅ | ✅ |
| Alterar status da montagem | ✅ `build status` | ✅ | ✅ `/build/status` | ✅ `/api/v1/builds/status` |
| Cancelar montagem | ✅ inclui `planned` | ✅ inclui status `planned` | ✅ `/build/cancel` inclui `planned` | ✅ `/api/v1/builds/cancel` inclui `planned` |
| Excluir montagem não executada | ✅ | ✅ | ✅ `/build/delete` | ✅ `/api/v1/builds/delete` |
| Relatório de montagem | ✅ | ✅ | ✅ | ✅ |
| Exportar JSON | ✅ | ✅ via menu `a`/`:` | ✅ barra superior/painel | ✅ |
| Exportar CSV componentes/estoque | ✅ | ✅ | ✅ barra de ações/barra superior | ✅ |
| Backup/restauração | ✅ | ✅ via menu `a`/`:` | ✅ barra superior/painel + backups diários | ✅ |
| Painel/indicadores | — | ✅ `d` | ✅ `/` | ⚠️ endpoints pontuais |

## 9. Pontos de atenção e lacunas observados

### 9.1 Funcionalidades ausentes

Não há lacunas funcionais abertas neste escopo: `/parts`, `/stock` e
`/movements` têm paginação na Web, `GET /api/v1/parts`, `/api/v1/stock` e
`/api/v1/movements` retornam envelopes paginados e o OpenAPI em
`/api/v1/openapi.json` documenta todas as rotas com esquemas e parâmetros.

### 9.2 Desalinhamentos entre TUI, CLI e Web/API

A interface Web foi reformulada para operar como a TUI: telas em tabela com
seleção de linha (clique, setas, `Home`/`End`, `Enter`/duplo clique),
ordenação local por cabeçalho (exceto colunas de ações), barra de busca, barra
de ações com botões que abrem os formulários em modais (sem campo de comando
CLI livre), ações de linha em menus suspensos `⋯` (com formulários de edição
em diálogo para manter as linhas uniformes), barra de status, tema
claro/escuro e atalhos (`/`, `1`–`5`, `p`/`s`/`b`/`m`, `a`, `r`,
`d`, `?`, `Esc`). Todas as ações de CLI/TUI/API passaram a ter botão/formulário
Web, inclusive exportação CSV de componentes/estoque, histórico de estoque,
metadados adicionais do componente, importação de BOM por caminho e
visualização/verificação/relatório/lista de compras da BOM, planejamento e
reserva de montagem e consulta de lista por ID em Movimentação. Os assets CSS/JS
são externos (`/assets/app.css`, `/assets/app.js`), o CSS inline foi
consolidado e o link Voltar após ações preserva a última URL/filtros/seleção da
tela via `sessionStorage`. O servidor recebeu cabeçalhos de segurança/CSP,
validação de origem em mutações e autenticação opcional por
`PARTNEST_WEB_TOKEN` (Bearer/Basic) para uso remoto atrás de TLS.

Os desalinhamentos específicos da TUI foram corrigidos: o painel de ações, o
menu `a`, a ajuda `?`/`F1`, o teclado e o clique de mouse derivam do mesmo
registro de ações; os atalhos `n`/`v` em Montagens operam a lista vinculada à
ordem selecionada; as operações antes inalcançáveis (`build plan`,
`build reserve`, `build cancel`, `bom purchase-show`, exportação JSON, backup e
restauração) estão expostas por atalhos ou pelo menu `a`; as ações de
manutenção de componentes, metadados, estoque e linhas de BOM foram expostas
via ações/atalhos e wizards; e a CLI de `build consume` cobre os campos
opcionais correspondentes. Na Web/API, as rotas antigas passaram a retornar a
mensagem detalhada do domínio em página/JSON de manutenção, a Web ganhou
importação/exportação e manutenção de placa/revisão e montagem, e a API foi
ampliada para cadastro, importação, manutenção, compras, montagem, exportação e
backup/restauração. Na CLI foram adicionados `bom purchase-status`,
`bom purchase-delete`, `build status`, `board update`, o cancelamento de ordens
`planned`, a atualização parcial em `part-update` e o anúncio de `stock-csv`
na ajuda/erros de exportação. A consulta a distribuidores também foi estendida
para CLI (`part-lookup`/`part-enrich`), Web (`/parts/lookup` com revisão
editável e `/parts/enrich`) e API (`GET /api/v1/distributors/lookup` e
`POST /api/v1/parts/enrich`), reutilizando a mesma regra de fallback e
correspondência de MPN da TUI. Também foram alinhados: a edição de placa/
revisão na TUI passou a usar `bom::update_board`; a Web passou a aceitar custo
unitário opcional na entrada e motivo opcional na saída de estoque; o
relatório Web de montagem exibe todas as ordens e colunas; e as transições de
status de montagem passaram a validar estado, reservas e disponibilidade de
estoque. A busca de componentes/saldos (`/parts`, `/stock`, `stock --search`,
`GET /api/v1/parts`, `GET /api/v1/stock`) passou a reutilizar o mesmo predicado
do catálogo (`catalog::PART_SEARCH_PREDICATE`), e `/movements` e `GET
/api/v1/movements` receberam filtros `search` e `type`. A página Web
`/bom/purchase-list` passou a exibir controles de status/exclusão e formulário
de vínculo para linhas órfãs, com propagação para a BOM e demais listas órfãs da
mesma revisão. O campo `symbol` foi alinhado entre CLI, TUI, Web, API,
importação/exportação CSV e JSON, busca, listagens e detalhes.
### 9.3 Regras implementadas que merecem validação de produto

1. **Imutabilidade da revisão:** bloquear nova importação de BOM quando existe
   qualquer lista de compras ou ordem de montagem para a revisão, mesmo que
   estejam `waiting`/`planned`/`cancelled`. Excluir a placa/revisão só é
   possível se essas entidades forem removíveis. Na CLI/Web/API,
   `bom::update_board` também aplica imutabilidade à edição de nome/arquivo de
   origem de revisão já usada.
2. **Edição pela TUI:** a edição de placa/revisão na TUI agora usa
   `bom::update_board`, compartilhando com CLI/Web/API as validações de nome
   vazio/duplicado e a imutabilidade de nome/arquivo de origem de revisão já
   usada por compras/montagens. Renomear placa ou alterar descrição continua
   permitido mesmo com revisão em uso; validar se essa distinção e o bloqueio
   de renomear revisão em uso atendem ao fluxo de trabalho.
3. **Transição manual de status de montagem:** `update_status`
   (CLI/TUI/Web/API) permite apenas `planned` → `reserved`, `reserved` →
   `in_progress`/`completed`, `in_progress` → `completed` e repetição do estado
   atual; `completed`/`cancelled` são terminais. Reservar exige e cria reservas
   reais. Para concluir manualmente, as perdas já registradas são descontadas
   da demanda remanescente, de modo que uma perda sem reposição não bloqueia a
   conclusão se as reservas restantes cobrirem a necessidade; reservas
   ausentes, extras ou com saldo indisponível ainda bloqueiam. Decisão
   implementada; validar em uso se esse tratamento de perdas atende ao fluxo.
4. **Status de lista de compras:** o status é uma decisão manual entre
   `waiting` e `executed` (CLI/TUI/Web/API), independente de recebimentos e de
   edições em linhas. Receber itens não altera o estado; uma lista marcada
   manualmente como `executed` fica bloqueada para edição/exclusão. Decisão
   implementada com teste de regressão para recebimento e edição de linha.
5. **`purchase-show`** mostra apenas linhas com falta; após recebimento total,
   a lista aparece sem linhas e com `No missing components`. Decisão
   implementada.
6. **Custo e motivo de estoque:** `/stock/in` e os demais canais coletam custo
   unitário opcional e `/stock/out` coleta motivo opcional (padrões `web`,
   `manual`/`api`); CLI, TUI e API aceitam os mesmos campos, e custo
   informado deve ser finito e não negativo. O motivo de saída não é
   obrigatório em nenhuma interface; decisão implementada (na TUI, o wizard de
   saída omite `--reason` quando o campo fica vazio). A omissão de custo segue
   permitida sem política contábil adicional.
7. **BOMs com componentes não cadastrados:** a linha é preservada com
   `identifier` textual e `part_id` nulo; `check` a trata como faltante e o
   recebimento em lista de compras exige `part_id`. O fluxo de resolução pode
   ser feito por `bom line-link`/TUI `L`/Web `/bom/line-link`/API
   `POST /api/v1/boms/lines/link`, que vincula o componente do catálogo e
   propaga o `part_id` para `purchase_lines` órfãs da mesma revisão/
   identificador; o vínculo é permitido mesmo em revisão imutável (diferente
   de editar/excluir a linha). Decisão implementada.
8. **Disponibilidade de substitutos:** `bom check`, a geração de listas de
   compras, `build plan`, `build reserve`/`prepare` e `build consume` consideram
   os substitutos aprovados da linha; a alocação tenta o componente original
   primeiro e depois os substitutos em ordem de `part_id`, consumindo de fato o
   estoque reservado de cada componente. Decisão implementada; validar se a
   ordem de preferência original-antes-de-substituto é a desejada.
9. **Consultas online:** resultados só são aplicados quando o MPN retornado
   corresponde ao pesquisado (`matches_mpn`); sem correspondência ou credencial,
   o cadastro não é alterado. TUI, Web e API permitem revisar/editar os campos
   antes de aplicar; na CLI, `part-lookup` apenas consulta, `part-enrich --part`
   refaz a consulta para aplicar a proposta correspondente e `part-enrich` com
   campos revisados explícitos aplica esses dados diretamente, sem nova
   consulta. Fluxo em duas etapas mantido por enquanto.
10. **Exclusões de manutenção restritas e estorno com auditoria:**
    componente só pode ser excluído se não houver qualquer linha em
    estoque/BOM/compras/montagens (inclusive saldos zerados ou lotes
    consumidos ainda registrados); saldo/lote só são excluídos quando zerados
    e sem reservas. O estorno de movimentação preserva o lançamento original e
    registra uma movimentação compensatória inversa vinculada por
    `reversal_of` (com `reversed_by` derivado na consulta), mantendo ambos no
    histórico/API/exportação e com soma líquida zero; cada movimentação só pode
    ser estornada uma vez e compensações não podem ser estornadas. Recebimentos
    de compras (`source` `purchase-list:*`) continuam bloqueados para estorno
    individual. O estorno de saída recria o lote com quantidade e custo, mas
    sem o `lot_code` original. As mesmas regras estão expostas em
    CLI/TUI/Web/API. Decisão de auditoria implementada (opção de movimento
    compensatório).
11. **Backups:** além do backup automático pré-restauração
    (`partnest.pre-restore-<nanos>.db`), cada uso do banco cria no máximo um
    backup diário em `backups/partnest-YYYY-MM-DD.db`, com checkpoint WAL
    antes da cópia; a Web e a TUI listam esses backups para restauração. Ainda
    não há política de retenção/limpeza automática para backups diários ou
    pré-restauração.

### 9.4 Cobertura de testes existente

A suíte atual possui 172 testes automatizados cobrindo regras de catálogo,
estoque, BOM, compras, montagens, exportação/backup/restauração, TUI e rotas
Web/API. Entre eles estão testes do registro de ações/atalhos da TUI, menu `a`
e ajuda, lista vinculada em Montagens, confirmação de exclusão, metadados de
wizards, campos opcionais de estoque/consumo, manutenção/exclusão de
componentes e metadados, exclusão/estorno de estoque, edição/exclusão/vínculo
de linhas de BOM, atualização de placa/revisão com imutabilidade (incluindo a
edição pela TUI), máquina de estados de montagem com reservas reais,
conclusão parcial/manual e rejeição de reservas ausentes ou saldo insuficiente,
status manual de compras independente de recebimentos/edições, estorno de
movimentações com lançamento compensatório preservando o original (incluindo
transferências, bloqueio de estorno duplicado/compensação, migração de esquema
(inclusive aplicada automaticamente ao atualizar a TUI) e par exibido em
TUI/Web/API), backup diário único por dia e listagem/seleção
de backups na TUI, backup automático do `restore`, saída de placa montada via
`build consume` na
CLI, fluxos TUI de manutenção e testes de integração Web/API que sobem o
servidor local e cobrem OpenAPI, catálogo/estoque (incluindo custo unitário
opcional e motivo na Web), placas/BOM, compras, montagens, relatório de
montagem Web completo, exportação JSON/CSV/estoque, backup/restauração,
uploads CSV/XML, mensagens detalhadas de manutenção, consulta a distribuidores
com provedores simulados (CLI, TUI/Web/API, fallback, erro, sem correspondência
e aplicação revisada com preservação de parâmetros/referências) e comandos de
paridade CLI (`bom purchase-status`, `bom purchase-delete`, `build status`,
`build cancel` para `planned`, `board update`, `part-update` parcial e formatos
de exportação), além de busca consistente por alias/tag/parâmetro/fabricante em
`/parts`, `/stock`, `/api/v1/parts` e `/api/v1/stock` e filtros `search`/`type`
em `/movements` e `/api/v1/movements`, além do vínculo de linhas de compra
órfãs (com propagação para BOM e listas irmãs), dos controles de status e
exclusão na página Web da lista de compras, de paginação Web/API (metadados,
limites, página além do fim, preservação de filtros e envelope), do campo
`symbol` em CLI/TUI/Web/API/CSV/JSON/busca, de `part-enrich` CLI com campos
revisados explícitos sem rede, da completude do OpenAPI (todas as rotas,
esquemas, referências, parâmetros e paginação), do uso de substitutos aprovados
em planejamento/reserva/consumo de montagem e da conclusão manual após perda
sem reposição de reserva, além dos testes Web de proteção por token/origem,
cabeçalhos de segurança, assets externos e presença dos formulários/botões de
ação em todas as telas. Para revisão
funcional, os cenários deste documento podem ser usados como roteiro manual
complementar, especialmente nos fluxos TUI/Web e nas lacunas listadas acima.
