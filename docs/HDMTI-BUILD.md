# HDMTIDesk: gerar os instaladores para Windows

O mesmo código gera dois programas, escolhidos por `HDMTI_VARIANT`:

| | Cliente | Suporte |
|---|---|---|
| Arquivo | `HDMTIDesk-Cliente-<versão>-x64-install.exe` | `HDMTIDesk-Suporte-<versão>-x64-install.exe` |
| Nome interno | `HdmtiDesk` | `HdmtiDeskSuporte` |
| Conexões | só recebe | conecta e recebe |
| ID | do computador | próprio, para conviver com o Cliente no mesmo computador |
| Senha permanente padrão | sim (hash com salt) | não |

## Variáveis

| Variável | Obrigatória | Uso |
|---|---|---|
| `HDMTI_VARIANT` | sim | `cliente` ou `suporte` (o workflow define) |
| `HDMTI_SERVER_KEY` | sim | chave pública do servidor |
| `HDMTI_DEFAULT_PASSWORD` | só no Cliente | senha permanente padrão; `build.py` a troca por hash + salt |
| `HDMTI_PACKAGE_PASSWORD` | só no Cliente | criptografa o instalador; 16 caracteres ou mais, só letras, números, `-` e `_` |
| `HDMTI_UPDATE_SIGNING_KEY` | sim | chave privada Ed25519 (PEM) que assina as atualizações |
| `HDMTI_UPDATE_KEY` | sim | 32 bytes em base64; criptografa a atualização do Cliente |
| `HDMTI_ID_SERVER`, `HDMTI_RELAY_SERVER`, `HDMTI_API_SERVER` | não | trocam os servidores definidos em `src/hdmti.rs` |

Nunca grave esses valores no repositório. No GitHub, use *Settings > Secrets and variables > Actions*.

## Onde gerar

O instalador do Cliente leva o hash da senha, e no RustDesk quem tem esse hash consegue entrar nas
máquinas. Como este repositório é público, ele sai do build em um `.7z` criptografado com
`HDMTI_PACKAGE_PASSWORD` (abra com o 7-Zip). Trate o `.exe` como uma senha: não o publique em links
abertos. Para trocar a senha, mude o secret, gere de novo e atualize as máquinas.

Em *Actions > HdmtiDesk Windows > Run workflow*, escolha a branch. Os dois instaladores ficam nos
artefatos da execução.

## Atualização automática

1. Em *Run workflow*, marque **Criar o rascunho da atualização automática**.
2. Teste os instaladores da execução.
3. Em *Releases*, abra o rascunho `hdmti-v<versão>-<número>` e clique em **Publish release**, com
   *Set as the latest release* marcado.

Cada programa instalado consulta a última release 30 segundos depois de iniciar e uma vez por dia. O
serviço do Windows instala sem pedir administrador e espera a sessão em andamento terminar. Se o
serviço estiver parado, o programa não estiver instalado ou a versão passar de 48 horas sem entrar,
aparece "Atualização pendente" com o botão para instalar.

Só entram pacotes assinados e com número de execução maior que o atual. Para desfazer uma versão,
gere e publique outra com o código anterior; apagar a release só impede novas instalações.

Guarde uma cópia de `HDMTI_UPDATE_SIGNING_KEY` e `HDMTI_UPDATE_KEY` fora do GitHub. Sem elas, as
máquinas instaladas não aceitam mais atualizações e precisam de instalação manual. Programas antigos
não aceitam uma chave nova.
