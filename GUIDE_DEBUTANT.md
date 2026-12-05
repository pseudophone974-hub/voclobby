# Guide débutant : tout faire depuis le navigateur (rien à installer)

Tu n'as besoin ni de Rust ni de programmation. GitHub construit le logiciel Windows pour toi,
et Render héberge le serveur gratuitement.

## Étape 1 - GitHub (construit le .exe)
1. Crée un compte sur https://github.com
2. En haut à droite : **+** -> **New repository**. Nom : `voclobby`. Choisis **Public**
   (le code ne contient aucun secret). Clique **Create repository**.
3. Dézippe `VocLobby.zip` sur ton PC.
4. Sur la page du dépôt vide, clique **uploading an existing file**.
5. Ouvre le dossier dézippé `voclobby`, sélectionne **tout son contenu** (y compris le dossier
   `.github`) et glisse-le dans la page. Attends la fin du chargement.
6. En bas : **Commit changes**.
7. Onglet **Actions** : une construction démarre toute seule (5 à 15 minutes la première fois).
   - Pastille verte -> clique sur l'exécution, descends à **Artifacts**, télécharge **VocLobby-windows**.
     Dézippe : tu as `VocLobby.exe` et `config.toml`.
   - Croix rouge -> clique dessus, copie le message d'erreur et envoie-le moi, je corrige.

## Étape 2 - Render (serveur gratuit)
1. https://render.com -> **Get Started** -> connecte-toi avec GitHub.
2. **New +** -> **Web Service** -> choisis le dépôt `voclobby`.
3. **Language : Docker**. **Instance Type : Free**. Clique **Deploy**.
4. Attends « Live ». Copie l'adresse en haut, du type `https://voclobby-xxxx.onrender.com`.
5. Dans `config.toml`, mets : `server = "wss://voclobby-xxxx.onrender.com"` (wss à la place de https).

Limites du gratuit : le serveur s'endort après 15 min sans activité et met environ 1 minute à se réveiller
quand quelqu'un se connecte (le logiciel réessaie tout seul). Tant que des joueurs sont connectés il reste éveillé.

## Étape 3 - Application Discord (une fois par personne)
1. https://discord.com/developers/applications -> **New Application**.
2. **OAuth2** -> Redirects -> ajoute `http://localhost` -> Save.
3. Copie **Application ID** (= client_id) et fais **Reset Secret** pour avoir le client_secret.
4. Colle-les dans `config.toml` entre les guillemets.

Chaque ami fait la même chose avec **sa propre** application (sinon il faut l'ajouter comme App Tester).

## Étape 4 - Jouer
1. Lance Discord, rejoins un salon vocal.
2. Double-clique `VocLobby.exe`. Au premier lancement, Discord demande d'autoriser : accepte.
3. Les amis qui ont le logiciel et sont dans le même salon apparaissent dans le lobby.
