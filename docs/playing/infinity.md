# Playing on Infinity

Started by the **Infinity Launcher**, Overbright has an **Infinity** entry in its main menu: public lobbies, your
Infinity friends, invitations and your record. It is an addition of this fork, not part of the original game, and it
is built on [Online play](online.md): the lobbies are its Game Room, its free roam and its races.

Started any other way, the entry is not there and the game contacts none of Infinity's services.

## Signing in

You sign in to Infinity in the Launcher, once for all your games. The game has no sign-in of its own: it uses the
account the Launcher has chosen, and your gamertag is your name in lobbies. If nobody is signed in, the Infinity entry
says so.

The name you typed for your career stays the career's: in a lobby everybody, you included, sees your gamertag, on the race
display and in the results too.

## The menu

| Entry | What it does |
|---|---|
| Find a lobby | The public lobbies, with how many racers are in each. A full lobby, or one of another version of the game, is listed but cannot be joined. |
| Create a public lobby | A public lobby: everybody on Infinity sees it. |
| Create a friends lobby | It is not listed. Friends come in by your invitation. |
| Friends | Who is online and what they play. Join a friend's lobby, invite them to yours, accept a request. |
| Invitations | Lobbies friends have invited you to. |
| Your record | Your place this month, what you won and lost online, and what you have raced in all. |

Up to eight racers share a lobby.

## The lobby

Making or joining a lobby opens the original game's **Game Room**: who is there, their cars, who is ready, and the race
that comes next. It works as in [Online play](online.md#the-game-room), with these differences:

- The host's **Online Race Mode Options** set the race, the number of players and **Access**: *Open* puts the lobby on
  Infinity's public list, *Join Code* takes it off, so that only friends you invite come in.
- **Back** goes to the Infinity menu and you stay in the lobby. There you invite friends, leave the lobby, go back to the
  Game Room, or choose **Free roam together** to drive the city; races can be picked from free roam's pause menu too.
  Players who drive near each other see the same traffic.
- After a race everybody who chooses Continue is in the Game Room again, ready for the next one.

The host can start once every other player has marked **Ready**. Somebody who drives around, or looks at the menus, is not
ready: they come back with **Infinity** in free roam's pause menu, then the first entry. In a career's free roam, go to the main
menu first.

### Chat

The Game Room has a chat under the list of players: **Tab** on the keyboard, the chat button on a pad, or a click. Everybody in
the lobby reads it. It goes through the host's game, is not kept after the lobby, and is not sent to Infinity's servers. You can mute a
player for yourself; the host mutes for the whole room, and can remove a player.

## How the games connect

One player's game is the host, and the others connect to it directly: neither the races nor the free roam run on a
server of Infinity's. A meeting server helps the two games find each other through their routers. Only when they cannot reach
each other does it pass the traffic on, which stays encrypted between the players.

The host sees the others' IP addresses, as in any game without a server in between. When the host leaves, another
player's game takes over if it can be reached, and everybody stays together. A game that takes over a public lobby
keeps it listed if it had joined from the list; one that came by an invitation does not.

The host's game checks with Infinity's public keys that each player is who they say they are, so nobody can play
under your gamertag.

## What is recorded

The game sends Infinity's records server for Overbright:

- **Every race you end**, online, in Quick Race and in the career: the mode, the track, your car, your place, time or
  drift score, every lap, top and average speed, distance and shifts. For an online race, the whole result list
  with the other racers' gamertags.
- **Every stay in a lobby**: the first part of its code, whether it was public, whether you hosted, how long you stayed and the most
  players there were.

It is kept under your gamertag. The records server stores no IP addresses, no e-mail address and nothing of your Infinity
sign-in. Anybody who knows your gamertag can ask it for your record, and your times can stand on its boards.

A race that cannot be sent waits in a file on your computer and is sent later. Not recorded: dyno runs, replays and
races on tracks you made yourself.

An online race counts once two of its racers have sent the same result. Each racer you leave behind gives you a point for the
month. **The points are this fork's own**: how the original's online ranking was worked out is not known. A result the
host's game doubts is kept but stands on no board.

## When it does not work

| The game says | What to do |
|---|---|
| That you are not signed in | Sign in to Infinity in the Launcher, then come back to the menu. |
| That there is no meeting server | It was turned off for this start (`OVERBRIGHT_ONLINE_RENDEZVOUS`), so lobbies cannot be made or joined. |
| That it could not connect | The host may have just left. Look again. If it happens with every lobby, your network may block UDP. |
