# Sonarion

[English](README.md) | **Français**

[![Release](https://img.shields.io/github/v/release/StillUploading/sonarion?label=release&color=orange)](https://github.com/StillUploading/sonarion/releases)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-Linux%20x86__64-lightgrey.svg)](#pr%C3%A9requis)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-orange.svg)](https://www.rust-lang.org/)

Application de bureau Linux légère pour gérer les casques JBL en Bluetooth Low Energy.
Sonarion remplace les fonctionnalités essentielles de l'application mobile par une interface
native et un seul exécutable — sans interrompre la lecture audio.

![Sonarion](assets/screenshot.png)

> **Avertissement :** Sonarion est un projet indépendant et non officiel. Il n'est ni affilié, ni
> approuvé, ni sponsorisé par JBL ou Harman International. « JBL » est une marque de son
> propriétaire respectif, utilisée ici uniquement pour décrire l'interopérabilité. Sonarion
> n'embarque aucun code, firmware, logo ou ressource propriétaire de l'application d'origine.

---

## Fonctionnalités

- **Détection et sélection du casque** — liste les appareils JBL à proximité en BLE et gère
  automatiquement le changement d'adresse LE.
- **Batterie et informations** — niveau de batterie, charge en cours, identifiant produit, version
  du firmware et adresses Bluetooth.
- **Limitation du volume (Safe Sound)** — active ou désactive la limite de volume du casque.
- **Égaliseur** — 7 préréglages pour le JBL Tune 720BT : Off, Studio, Bass, Club, Extreme Bass,
  Vocal, Jazz.
- **Smart Audio / Video** — modes Normal, Audio ou Vidéo.
- **VoiceAware** — Désactivé, Faible, Moyen ou Élevé.
- **Arrêt automatique** — désactivé ou 15 / 30 / 60 / 120 / 180 / 240 minutes.
- **Invites vocales** — voix complètes ou tonalités seules ; affiche la version du pack de langue.
- **Non intrusif** — se connecte uniquement au canal de contrôle du casque. La connexion audio
  Bluetooth classique (A2DP) reste active pendant l'écoute.

## Compatibilité

Validé sur le **JBL Tune 720BT** (firmware 2.9.0).

| Catégorie | Détails |
|---|---|
| **Pleinement pris en charge** | JBL Tune 720BT |
| **Fonctionnement partiel possible** | Autres modèles JBL utilisant le même jeu de commandes Harman U3 « `AA …` » sur BLE GATT (certains casques des séries Tune / Live). Les préréglages et modes Smart de l'interface sont spécifiques au 720BT. |
| **Non pris en charge** | Appareils utilisant Harman Protocol 4, le contrôle SPP/RFCOMM, le Bluetooth classique uniquement, les plateformes Avnera/Realtek ou des fonctions TWS avancées. |

Les commandes disponibles sont détaillées ci-dessous ; toute fonction non prise en charge par le
firmware du casque est simplement ignorée par celui-ci.

## Prérequis

- Linux (testé sur Debian) avec X11 ou Wayland
- BlueZ 5.x actif, avec accès au bus D-Bus système pour l'utilisateur
- Un adaptateur Bluetooth compatible Bluetooth Low Energy
- Un casque JBL pris en charge, allumé et à portée

## Installation

### Option 1 — Binaire précompilé

Téléchargez la dernière version de `sonarion-linux-x86_64` depuis la page
[Releases](https://github.com/StillUploading/sonarion/releases) :

```bash
chmod +x sonarion-linux-x86_64
./sonarion-linux-x86_64
```

### Option 2 — Compilation depuis les sources

```bash
git clone https://github.com/StillUploading/sonarion.git
cd sonarion
cargo build --release
./target/release/sonarion
```

Dépendances (téléchargées automatiquement par Cargo) : `eframe`/`egui` pour l'interface, `zbus`
pour D-Bus et BlueZ, et `tokio` pour le runtime asynchrone. Aucun paquet de développement
supplémentaire n'est nécessaire en dehors d'une toolchain Rust standard et des bibliothèques
d'exécution déjà fournies par BlueZ et X11.

### Intégration au bureau (facultatif)

```bash
install -Dm755 target/release/sonarion ~/.local/bin/sonarion
install -Dm644 assets/sonarion.png ~/.local/share/icons/hicolor/512x512/apps/sonarion.png
install -Dm644 sonarion.desktop ~/.local/share/applications/sonarion.desktop
```

## Utilisation

1. Lancez `sonarion`.
2. Appuyez sur **Scan for devices** si votre casque n'apparaît pas, puis sélectionnez-le.
3. Appuyez sur **Connect**. L'indicateur passe au vert lorsque le canal de contrôle est prêt.
4. Modifiez les réglages : les changements sont appliqués immédiatement et l'interface reflète
   l'état du casque.

L'adresse BLE du casque peut changer après une extinction/rallumage ; Sonarion relance la
détection et l'affiche automatiquement avec sa nouvelle adresse.

## Fonctionnement

Sonarion communique directement avec le service GATT de contrôle du casque via BlueZ sur D-Bus.
Il ne touche **pas** aux profils audio Bluetooth classiques (A2DP/HFP) : la musique n'est donc pas
interrompue lors de la connexion, de l'actualisation ou de la fermeture de l'application.

```text
┌──────────────┐   D-Bus (BlueZ)   ┌──────────┐   BLE GATT    ┌────────────────┐
│  Sonarion    │ ◄───────────────► │  BlueZ   │ ◄───────────► │  Casque JBL    │
│  (GUI Rust)  │                   │  (hci0)  │   protocole AA│  (contrôle)    │
└──────────────┘                   └──────────┘               └────────────────┘
                                          │   Bluetooth classique (A2DP)
                                          └──────────────────────────► audio
```

### Résumé du protocole

Le protocole de contrôle a été reconstitué par l'analyse du comportement de l'application Android
officielle (observation en boîte noire) et de descriptions publiques d'appareils. Les trames ont
la forme `AA <cmd> <len> <payload>` sur le service GATT suivant :

- Service : `65786365-6c70-6f69-6e74-2e636f6d0000`
- Notifications (casque → hôte) : `…0001`
- Écritures (hôte → casque) : `…0002`

| Fonction | Commande |
|---|---|
| Informations appareil | requête `AA 11 00`, notification `AA 12 …` |
| Batterie | requête `AA 25 01 00` |
| Statut global (ANC, arrêt auto, préréglage EQ) | requête `AA 21 01 30`, notification `AA 22 …` |
| Limitation du volume get / set | `AA A5 01 01` / `AA A5 03 00 01 <0\|1>` |
| Préréglage d'égaliseur | `AA A2` (trame de 120 octets, longueur little-endian, Q ×10) |
| Smart Audio / Video get / set | `AA 82 00` / `AA 81 08 <aac> <sbc> <latency> <latency2>` |
| VoiceAware get / set | `AA 98 01 01` / `AA 98 03 00 <niveau> <on>` |
| Arrêt automatique set | `AA 33 04 <on> <min_lo> <min_hi> 00` |
| Invites vocales statut / set | `AA 93 01 04` / `AA 93 02 03 <0\|1>` |
| Langue des invites (lecture seule) | `AA 93 01 01` |

Remarques :

- L'ANC / Ambient Aware n'est pas exposé : le Tune 720BT n'a pas de réduction de bruit active et
  ignore `AA 31`, `AA 32` et `AA 91`. Le code protocole peut être étendu aux modèles compatibles.
- La lecture des courbes EQ personnalisées et de la balance gauche/droite n'est pas gérée par le
  firmware du Tune 720BT.
- Changer la langue des invites vocales nécessite un pack OTA et n'est pas implémenté.

## Dépannage

| Problème | Solution |
|---|---|
| Aucun appareil listé | Vérifiez que le casque est allumé et en mode annonce ; appuyez sur **Scan for devices**. |
| `Bluetooth adapter not found` | Vérifiez `bluetoothctl show` et assurez-vous que le service `bluetooth` est actif. |
| Accès D-Bus refusé | Vérifiez que votre utilisateur peut utiliser BlueZ (appartenir au groupe `bluetooth` suffit généralement). |
| Appareil listé mais connexion impossible | Rapprochez-vous, éteignez/rallumez le casque, puis relancez le scan et la connexion. |
| Valeurs obsolètes dans l'interface | Appuyez sur **Refresh state** pour réinterroger l'appareil. |

## Structure du projet

```text
sonarion/
├── src/
│   ├── main.rs        # interface egui
│   ├── ble.rs         # BlueZ D-Bus : scan, connexion LE, GATT, notifications
│   └── protocol.rs    # encodage/décodage des trames et préréglages EQ
├── assets/            # icône et capture d'écran
├── Cargo.toml
├── Cargo.lock
├── sonarion.desktop
├── README.md
├── README-fr.md
└── LICENSE
```

## Licence

MIT — voir [LICENSE](LICENSE).

---

[English](README.md)
