Every message is `{"endpoint":...,"data":...}`; `bwr_panel_send` takes the two parts, `bwr_panel_next` returns them. Each panel answers `GetStrings` with `GetStrings.response` (`{"strings":...}`); the lists below leave it out. A row marked Sent is a message the game's page sends to the game, which a program sends with `bwr_panel_send` the same way; a row marked Received is a message the game sends to the page, which `bwr_panel_next` returns. The second column is the message's data.

| `GameCreatePanel` | Data |
| --- | --- |
| Sent: `OnGameNameChanged` | `{"name":text}` |
| Sent: `OnPasswordChanged` | `{"password":text}` |
| Sent: `OnGameVisibilityChanged` | `{"visibility":text}`, the lowercase name of the choice |
| Sent: `OnGameSpeedChanged`, `OnTurnRateChanged` | `{"speed":n}`, `{"turnRate":id}` |
| Sent: `OnFileSelectionChanged` | `{"id":map entry id}` |
| Sent: `OnSetGameLimits`, `OnSetObserversAreReferees`, `OnDisableHotkeysChanged` | `{"useOriginalLimits":bool}`, `{"observersAreReferees":bool}`, `{"hotkeysDisabled":bool}` |
| Sent: `ShowFileBrowser`, `StartGame` | none |
| Received: `OnGameNameChanged`, `OnPasswordChanged`, `OnGameSpeedChanged` | `{"gameName":text}`, `{"password":text}`, `{"speed":n}` |
| Received: `OnPrivacyChanged` | `{"public":bool}` |
| Received: `PopulateGameTypes`, `PopulateSubTypes`, `PopulateTurnRates` | `{"gameTypes":[...]}`, `{"subTypes":[...],"selectedId":id}`, `{"turnRates":[...]}` |
| Received: `OnGameTypeChanged` | `{"id":game type id}` |
| Received: `OnFileBrowserSelectionChanged` | `{"entry":{"id":...,"fileBrowserEntryTitle":...,"isEUDMap":bool,"isSavedGame":bool}}` |
| Received: `OnRecentFilesContentAdded`, `OnFileBrowserContentChanging`, `OnMapSelected` | `{"entry":...}`, the recent list restarts, `{"entryID":...}` |
| Received: `OnOriginalGameLimitsChanged`, `OnCustomHotkeysChanged` | `{"originalGameLimits":...}`, `{"customHotkeysDisabled":...}` |

| `MapBrowserPanel` | Data |
| --- | --- |
| Sent: `OnFileSelectionChanged`, `OnFileActivated` | `{"id":entry id}` |
| Received: `OnFileBrowserContentChanging` | `{"locationTitle":text}`, the item list restarts |
| Received: `OnFileBrowserContentAdded` | `{"entry":{...}}`, one item |
| Received: `OnFileBrowserContentChanged` | `{"selectedId":id}`, the list is complete |

| `GameSearchPanel` | Data |
| --- | --- |
| Sent: `RefreshGameList`, `ClearSelectedGame`, `CreateGame`, `JoinGameLobby` | none |
| Sent: `OnSelectedGameChanged` | `{"selectedId":gameID}` |
| Received: `GameListInsert`, `GameListDelete` | `{"GameInfo":{"gameID":...,"gameName":...,"mapName":...,"maxPlayers":...,"numPlayers":...,"gameType":...,"creatorName":...,"private":bool,"createdTime":...,"visibility":n}}` |
| Received: `GameListUpdate` | `{"PrevGameInfo":{...},"CurrGameInfo":{...}}` |
| The list | The game sends the games while the screen opens and their changes about every 5 seconds after. A connection made later gets the changes and only the games still to come, so it sends `RefreshGameList` once for the whole list. A Battle.net join request of `bwr_lobby_create` holds the connection to this panel while it runs, so a program reads the list before it sends that request. |
| `GameInfo` keys `private`, `createdTime`, `visibility` | `private` is the bool that tells a private game; `visibility` is an integer sort key the server sets, and the panel lists games by `visibility` descending, then `createdTime` descending (it is no filter and decides no icon or whether the game can be joined). It is not the `"public"`/`"private"` text of `OnGameVisibilityChanged` in `GameCreatePanel`. |

| `PasswordPanel` | Data |
| --- | --- |
| Sent: `ConfirmPassword` | `{"password":text}` |
| Sent: `Exit` | none, closes the popup as its Cancel button |

| `GameLobbyPanel` | Data |
| --- | --- |
| Sent: `HostRequest` | `{"id":slot id,"request":text}`, the lowercase name of the slot menu choice, `ban` for Ban Player |
| Sent: `RequestRaceChange`, `RequestColorChange` | `{"id":slot id,"race":name}`, `{"id":slot id,"color":name}` |
| Sent: `SwapPlayers` | `{"fromSlot":id,"toSlot":id}` |
| Sent: `RequestPlayer` | `{"team":n}` |
| Sent: `RequestObserver`, `MakePublic` | none |
| Received: `SlotSetup` | the team layout |
| Received: `SetPlayerData`, `SetObserverData` | one slot, with its `id` and `state` (`open`, `human`, `computer` or closed) |
| Received: `SetLocalPlayer` | the local player's slot |
| Received: `SetMapStatus` | `{"mapstatus":[{"id":slot id,"percent":n},...]}`, the map download of each human slot |
| Received: `UpdateSelection` | `{"GameInfo":{...,"gameTypeId":...,"observersAreReferees":...}}` |

| `ChatPanel` | Data |
| --- | --- |
| Sent: `SubscribeToChatEndpoints` | none, sent on connecting |
| Sent: `SendChatMessage` | `{"message":text,"target":"Lan" or "CurrentBattlenetChannel"}` |
| Sent: `AcceptSquadInvite`, `DeclineSquadInvite` | `{"inviterName":text}` |
| Sent: `OnRaceSelectionConfirmed`, `OnRaceSelectionCanceled` | `{"selectedRaceId":id}`, none |
| Received: `OnMessage` | one chat line: `type` (such as `message`, `emote`, `whisperInbound`, `whisperOutbound`), `channel`, `channelName`, `sender`, `message` |
| Received: `ShowSquadInvite`, `HideSquadInvite` | `{"inviterName":text}`, none |
| Received: `ShowRaceSelect` | `{"currentRaceId":id}` |
| Received: `OnCopyUserNameToChat`, `OnWhisperUserNameToChat` | `{"userObject":{"name":...}}` |
