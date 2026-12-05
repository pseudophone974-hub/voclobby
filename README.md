# VocLobby

Un lobby 3D low-poly (style rétro console) qui tourne **à côté de Discord**.
Quand tu rejoins un salon vocal, ton personnage apparaît dans le lobby. Les amis qui ont aussi
le logiciel apparaissent quand ils rejoignent le même salon. Plus ils sont loin de toi, plus leur voix
baisse dans Discord ; plus ils sont proches, plus elle monte.

## Comment ça marche

```
 Discord (ton client)  <--- IPC local --->  VocLobby client  <--- WebSocket --->  lobby-server
   - salon vocal courant                       - lobby 3D                          - relaie les positions
   - qui parle                                 - calcule la distance                  entre joueurs d'un
   - volume par utilisateur  <-- SET_USER_VOICE_SETTINGS --                           même salon
```

- Le **son reste dans Discord** : le logiciel ne transporte aucun audio. Il règle seulement, sur *ton*
  Discord, le volume de chaque personne selon la distance. Chacun entend donc sa propre version du lobby.
- Le **salon vocal Discord = la room** : seuls les joueurs du même salon se retrouvent.
- Le **serveur relais** ne fait que transmettre les positions (très léger).

## Contenu

| Dossier   | Rôle |
|-----------|------|
| `shared/` | Protocole réseau + courbe distance -> volume (testée) |
| `server/` | `lobby-server` : relais WebSocket |
| `client/` | `lobby-client` : le logiciel (Rust + macroquad) |

## 1. Tester sans Discord (recommandé en premier)

```
cargo run --release -p lobby-client -- --demo
```

Trois bots se promènent. Tu vois le volume qu'*aurait* chacun (pourcentage au-dessus des têtes et barres
à droite). Rien n'est envoyé à Discord. Sans `client_id` dans la config, le mode démo est automatique.

## 2. Créer l'application Discord

1. <https://discord.com/developers/applications> -> **New Application**.
2. **OAuth2** -> *Redirects* -> ajoute exactement `http://localhost`.
3. Note le **Client ID** et fais **Reset Secret** pour obtenir le **Client Secret**.
4. Mets-les dans `config.toml` (créé au premier lancement à côté de l'exe / dans le dossier courant).

**Limite importante** : les scopes RPC (`rpc`, `rpc.voice.read`, `rpc.voice.write`) ne sont pas ouverts à
tout le monde. Ils fonctionnent pour le **propriétaire de l'application** et ses **App Testers**
(Developer Portal -> ton application -> *App Testers*, jusqu'à ~50 personnes). Deux options pour un groupe d'amis :
- chacun crée sa propre application Discord (il en est propriétaire) et met son Client ID/Secret dans sa config, ou
- tu invites tes amis comme App Testers de la même application (ils doivent accepter l'invitation).

Au premier lancement, Discord affiche une fenêtre « Autoriser » : accepte. Le token est mémorisé dans
`discord_token.json`.

## 3. Lancer le serveur relais

Sur une machine joignable par tes amis (un PC avec le port redirigé, ou un petit VPS) :

```
cargo run --release -p lobby-server            # port 9002
cargo run --release -p lobby-server -- 9100    # autre port
```

Pour tester seul : le défaut `ws://127.0.0.1:9002` suffit. Pour jouer à plusieurs, chaque ami met
`server = "ws://ADRESSE_IP:9002"` dans son `config.toml`.

## 4. Lancer le client

```
cargo run --release -p lobby-client
```

Lance Discord d'abord, rejoins un salon vocal : le personnage apparaît.

## Commandes

| Touche | Action |
|--------|--------|
| ZQSD / WASD / flèches haut-bas | Se déplacer (Maj : courir) |
| Clic droit + souris, flèches gauche/droite | Tourner la caméra |
| Molette | Zoom |
| P | Activer/désactiver la proximité (désactivée = tout le monde à 100 %) |
| F2 | Rendu pixelisé basse résolution (F3 : retourne l'image si elle est à l'envers) |
| Échap | Quitter (remet tous les volumes à 100 %) |

## Réglages (`config.toml`)

- `audio.near` / `audio.far` : distance où le volume est maximal / nul.
- `audio.curve` : 1.0 linéaire, plus grand = chute plus rapide.
- `audio.max_volume` : 100 = normal Discord (200 maximum).
- `display.pixelate`, `display.pixel_height` : look pixelisé.

## Limites connues

- Le logiciel **écrase** le volume Discord que tu avais réglé pour chaque ami pendant qu'il tourne ; à la
  fermeture normale tout repasse à 100 %. Si le programme plante, rouvre-le puis ferme-le avec Échap,
  ou remets les volumes à la main.
- Pas de vérification d'identité côté serveur : n'importe qui connaissant l'adresse peut annoncer un
  `user_id`. Acceptable entre amis, pas pour un serveur public.
- Le serveur parle en `ws://` non chiffré (suffisant pour des positions ; mets un proxy `wss://` si besoin).
- Les pseudos sont affichés en ASCII (la police par défaut ne gère pas les accents/emojis).
- Les textures sont générées dans le code (dalles bleues, panneaux). Pour un vrai look « PS3 », remplace
  le décor dans `client/src/scene.rs` ou ajoute des modèles/textures plus tard.

## Autre piste si le RPC Discord pose problème

Le **Discord Social SDK** propose un chat vocal intégré à ton propre logiciel avec volume par participant.
C'est plus officiel, mais le son passe alors par ton application et non par le client Discord ouvert.
