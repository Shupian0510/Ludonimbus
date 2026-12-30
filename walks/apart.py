#!/usr/bin/env python3
"""How copies of a game are synced with each other, as settled with #369's thread on 24 December: in the folders of the save lines,
not on the card. Worlds, judge and book are those of joining.py, which walks the form that was given up.

  on    a small file in the folder of each of the two lines, written once, never changed: "read me together with that line".
        Whoever lists a line sees it. Nothing is written on the card.
  off   this copy goes to a line of its own, a new one. The saves here count as new from then on, and the first version on the new line
        says only itself: not whom the copy had seen. So whoever turns it on again is asked once whenever the two sides differ.
  Every copy writes to its own line only. A line that a PC with 1.1.1 or a Switch reads gets a copy of the newest version from
  whoever sees that it lacks it.
  Steam carries the saves between the devices that belong to it (D, E) as they are, and tells nobody. In the world `hand` people do that:
  they copy the saves of one device over those of another.
  A device that was put back on 1.1.1 does what the decide.rs of 1.1.1 says (by_111), with what the new version left in state.json.

One version is over another when its list says so, by name; the lists are what `knows` is here. A list holds names of versions only: of
what was played and isn't uploaded yet nobody can say anything. Whoever reads looks at nothing else. The contents are looked at by the one
who has the saves:
  unplayed   they are every version with the same contents. Were they changed from outside, nothing of what was known before goes for them.
  played on  a version with the contents of the start that turned up later is the start, too, if it can be seen that nothing happened since:
             it says that the start is in it; every session since then was seen being played: a program has watched it from start to end, and nobody
             had what came of it before, nor has another device uploaded the same since, unless Steam may have brought it there; nothing has turned up in the
             lines read here since the saves were last at hand with nothing unsent, but what has the contents of the start, neither in the
             history nor beside it, nor in the recycle bin of what lay beside; and its contents didn't come back by hand (played_on). For whoever gave up what was played here had it
             in hand and put something else in its place: that has a number of its own, or what was given up lies beside.
             When the saves of a device became another version by themselves, and that one doesn't hold the one they were, or a program had seen
             saves here that were never uploaded, somebody may have given something up there: the device uses up a number for it, and nobody can
             look that up.
             Whoever gives up saves that were never uploaded uploads them first, beside the history. And a version says of itself: what had
             been seen before its contents came about, where a user's choice has added to its list; and which one it is, when it was only
             written because the user went along with the other side. Who has that very one by its number goes on from it also when nobody
             watched, as long as nothing else has turned up, looked at as after a sleep, and what is here wasn't there before.
  A device that Steam keeps may be given other saves while it sleeps in the middle of a session, and nobody sees it. It looks on waking, and
  until it is level again it takes less for granted: what was newest next to the start then doesn't count as there before, nor what those say
  they have seen, unless the saves here held its contents long ago; and a start that somebody had chosen over something that is news here
  proves nothing.
  The cloud doesn't keep for ever what isn't the newest any more: a list then names what nobody can look at.

  apart.py [rules] [depth] [seconds] [world] [switches at most] [how often one is put back on 1.1.1] [how many versions are cleared out of the cloud]
With +cut after the name of the rules (`apart+cut`) a sync may also be stopped when it has read what is there, and before it uploads anything;
and so may what a user picks when the saves are in place and noted, and not uploaded yet.
rules: apart    All rules. Before the first small file the device writes into its own file on which line it is; then come the two
                small files, then the saves. Whoever reads two lines and finds the small file in one of them only puts the other
                one there.
     left out or done otherwise, to see that it is noticed. Lines and switches:
       late     where the copy is gets into its own file only after everything else
       half     nobody puts the second file there but the one who began
       early    the merged saves are uploaded before the files are there
       same     going off to a new line is nothing new to know
       back     off goes back to the line the copy had once
       names    the count of a device means the same on every line
       alone    a line of 1.1.1 or a Switch gets no copy: nothing is lost, but it falls behind
       unread   a line isn't read any more once nobody is on it and all on it is known
       unaware  the saves here don't take over the other names they have in the lines read, when a switch is turned on
       waiting  what a user has chosen is put on another line only when it has been seen that a device on 1.1.1 reads that one
       bare     a line of 1.1.1 or a Switch gets no copy when the contents there are the newest already, though its list says less
       blurred  turning off doesn't look at the saves here first
       oldsame  state.json names the older version of the own line that has the contents of these saves, for the day that 1.1.1 is put back
     what counts as the same save:
       reads    whoever reads goes by the contents, too: what was played on from the very same contents counts as going on from them
       guess    whoever writes takes the same contents for the ones it goes on from, also when nobody watched that
       later    as it was until 24 December, morning: a version that turns up later with the contents of the start is the start, if a program
                watched every session since, that version says that the start is in it, and it doesn't say that it knows a later one of this
                device's. Wrong once Steam has carried what was played on to another device
       loose    the same, whether that version says that the start is in it or not
       named    as it was until 24 December, evening: nothing that the version says it has seen can hold what was played here. It looks for a sign
                that somebody has given that up, and takes the start for granted when it finds none; 1.1.1 leaves none, nor does a copy by hand
       trust    whatever has turned up since, the start is enough
       history  what has turned up in the history isn't looked at
       beside   what has turned up beside the history isn't looked at
       binned   the same only for what a user has deleted from there
       byhand   a version whose contents came back by hand counts like one that somebody chose in a program
       silent   saves that became another version by themselves, and aren't uploaded, use up no number
       listed   all that the start says it has seen counts as there before, not only what had been seen before its contents came about
       mute     it needn't say that the start is in it
       next     nor that anybody saw it being played when it lies next to the start, or that it was made from one with the same contents when it goes over
                nothing but what had been seen before the start (the four points as they were until 29 December, 20:30)
       twins    of two that could both be the version the start comes from one is taken
       aside    what lies beside the history doesn't count as there before when a session ends with the same contents
       copied   nor does it matter that another device has uploaded the same contents since (until 29 December, 21:00)
       said     it matters only when that version says that it was played, not when it has something in it that the start hasn't (until 29 December, 21:30)
       wholly   what the start has in it is all it says it has seen, not what had been seen before its contents came about. Only for devices that Steam
                keeps; with one that Ludonimbus syncs any other device's version with the same contents matters, for Steam doesn't bring them there
       swings   what a game has come back to by itself once isn't taken for put back by hand, also when a session ends with it, not only when somebody
                else has taken the very version these were played on from
       gone     saves that were never uploaded and that a program has seen here can be put away by hand, and nobody is told
       once     it is enough that the saves were like this once before: what somebody puts back by hand was that, too
       parent   going back to see whether the game has come back to these saves by itself before, each version is followed to the one it names as the one it goes on
                from, also a copy that was put there for somebody else and the first one of a 1.1.1 (until 30 December, 01:40; seen with the real programs only)
       newest   it doesn't matter whether what is replaced has been there before, too: once a game has come back to these saves by itself, somebody may
                put them back by hand over something new (until 30 December, 02:30)
       onlyours nor does it matter that these saves are on a line this device doesn't read: there nobody has watched, and a version that says it is
                the very one these were played on from is taken for it (until 30 December, 02:40)
       laid     whoever goes on from the very one by its number may also have here what was in the lines before: what somebody has put back by hand
                (until 29 December, 21:00)
       blind    it doesn't matter whether anybody watched
       moves    what was in the cloud is noted anew at every reading, not only when nothing here is unsent. Shows only with +cut: without it
                every reading is followed by the upload
       origin   where only the contents of the start are known, every version with them is the start
       whole    there the version they come from isn't looked at itself: all that it says it has seen was there before
       anew     what a user chose says what had been seen before that choice, not before its contents came about
       oldall   a version of 1.1.1 says nothing of that, and is taken to have seen all of its list before
       doze     that a device slept makes no difference
       asleep   nobody looks on waking, and it doesn't matter either whether somebody had chosen the start (how step 2 leaves it)
       tops     only the newest next to the start don't count as there before after a sleep, not what they say they have seen (as it was until
                24 December, evening)
       looked   whatever was seen on waking is as good as seeing that nothing was put in, also when the cloud hasn't got it any more
       chosen   it doesn't matter whether somebody had chosen the start over something else (as it was until 24 December, evening)
       wide     it matters also when all it was chosen over had long been known here: two that sleep in every session ask for ever (days.py)
       upload   long known is what was in the cloud when this device uploaded its last session, not what was there before that session began (as it was
                until 24 December, 21:00): what is uploaded late comes after what somebody else has played on from it
       itself   the version of that session itself doesn't count as long known: whoever has chosen something over it makes this device ask at every sync
       older    a version says which one it is also when the user put an older one back or kept these: that is their own wish. Nothing here
                shows it: it takes a user who puts back from the list the very save that is in hand
       unnamed  saves that were never uploaded are given up without a word
       clear    a user who goes along with the other side leaves no new version where it is clear what was given up was played on from (dev, and
                step 2): nobody is told of that choice
       outside  a version whose contents nobody saw coming about (Steam brought them, or a hand) says nothing of what had been seen before them, as
                if all it has seen had been
       adds     what was known before the saves were changed from outside still goes for them
       behind   an older version that somebody has put here by hand is taken for being behind
       sideorig where only the contents of the start are known, the version they come from is looked for beside the history, too: that one was given up
       putback  whether somebody has put back what is in hand counts only when it was there at the last look or lies beside the history, not when
                another device has uploaded it since
     done otherwise, mostly to see how many questions that makes; all but `asks`, `nolook` and `quiet` without any trouble:
       goesup   older saves that somebody has put here by hand are uploaded as played on from where the device was, and its user isn't asked (how
                step 2 leaves it)
       asks     nobody goes by the contents of what was played on from, nor of what is in hand
       hold     only what is in hand is told by its contents: a device that is played offline asks after each time (days.py)
       number   nobody says which one a version is that was only written because the user went along with the other side
       copies   an older version once more, lying next to the start, counts as something else: after a sleep it wasn't there before
       every    nobody says what had been seen before its contents came about, and nothing is taken for granted
       nap      a session in which a device that Steam keeps slept counts as one that nobody watched
       nolook   nobody looks on waking; what lay next to the start doesn't count as seen when the device slept
       list     on waking Steam's own list of the game's files is looked at, too: it says whether Steam has put anything in. When it has, and the
                game has saved since, the session counts as one that nobody watched; when it hasn't, as one without sleep
       alike    who has never synced, or is still being asked, is at whatever version has the same contents: what it kept itself is no name of
                these saves (step 2 until 29 December, 22:00)
       stays    who has turned it off, and has the same saves as one on the line it left, is at that one again when it is turned on, instead of at one of its own
       eachname every name that what is here has must be in the newest, not only the one these saves were last at: a device on which nobody has played is
                asked because the same saves were uploaded once more by somebody else (until 29 December, 22:00)
       lastonly only what is in hand now is compared with what others have uploaded since, not what the earlier sessions since the start ended with
       often    a game whose saves are one of a few kinds only is asked about every day once it was forked, for each session ends as the saves were before
       quiet    several newest versions, all known here, and these saves are one of them: the device doesn't say so
       daily    a line nobody is on any more is read once a day only
       first    the small file goes into its own line first, then into the other's
       unnoted  the device doesn't note for itself that it was asked to
       rash     a line gets a copy even when something on it is unknown to the newest
       seen     after going off the first version still says whom the copy had seen: only the other side's playing makes it ask again
       again    whoever finds more names for the saves here uploads the list once more
"""
import sys, time, itertools, collections, functools, os
arg = lambda i, d: type(d)(sys.argv[i]) if len(sys.argv) > i else d
# How the rules stand since 29 December, 22:10. To go back to an earlier wording set the one to "" (BEFORE: copy, own; NAMED, THIRD: 1).
GONE111 = os.environ.get("GONE111", "1"); LUDONAME = os.environ.get("LUDONAME", "1"); KNOWNSTART = os.environ.get("KNOWNSTART", "1"); PARENT111 = os.environ.get("PARENT111", "1"); ASIDE111 = os.environ.get("ASIDE111", "1")
THERE = os.environ.get("THERE", "2"); MIDST = os.environ.get("MIDST", "1"); FROM = os.environ.get("FROM", ""); DUP = os.environ.get("DUP", "ABCDEG"); BEFORE = os.environ.get("BEFORE", "empty"); PLAYED = os.environ.get("PLAYED", "said"); BESIDE = os.environ.get("BESIDE", "1"); NAMED = os.environ.get("NAMED", ""); SIDE = os.environ.get("SIDE", "1"); ORIG = os.environ.get("ORIG", "1"); THIRD = os.environ.get("THIRD", ""); DUPS = [0, 0, 0]; ORIGINS = [0]; AGAIN = [0]; PASTS = [0]; PUT = [0]; RULES, *CUT = arg(1, "apart").split("+"); PLAIN = RULES != "named"; UP = RULES == "goesup"; SCAR = RULES not in ("named", "chosen", "asleep", "doze") and ("all" if RULES == "wide" else "new"); DEPTH = arg(2, 5); LIMIT = arg(3, 100.0); WORLD = arg(4, "group"); PICKS = arg(5, 2)
QUEUE = os.environ.get("QUEUE", "1"); MADE = os.environ.get("MADE", "1"); BIN = os.environ.get("BIN", ""); TOOK = os.environ.get("TOOK", "new"); ONCE = os.environ.get("ONCE", "sync"); FEW = os.environ.get("FEW", "took"); LISTED = os.environ.get("LISTED", ""); PUTBACK = os.environ.get("PUTBACK", "ask"); LAST = os.environ.get("LAST", "1"); SMALL = os.environ.get("SMALL", ""); WAY = os.environ.get("WAY", "any"); NAMED_ = ("own", "proof", "skip", "any"); START_ = os.environ.get("START_", "1"); LOST = bool(os.environ.get("LOST", "1")); FORGET = int(os.environ.get("FORGET", "0")); STRICT = os.environ.get("STRICT", "1"); FALSE = [0, 0, 0]; APART = [0]
if RULES == "next": SIDE = ""; THIRD = "1"
if RULES == "twins": ORIG = ""
if RULES == "aside": BESIDE = ""
if RULES == "copied": ONCE = ""
if RULES == "said": ONCE = "1"
if RULES == "wholly": LISTED = "1"; ONCE = "in"
if RULES == "swings": FEW = "1"
if RULES == "often": FEW = ""
if RULES == "once": FEW = "once"
if RULES == "gone": LOST = False
UPLOST = os.environ.get("UPLOST", "1"); BOOK = os.environ.get("BOOK", "1"); OWNENDS = os.environ.get("OWNENDS", "1"); USEDUP = os.environ.get("USEDUP", "1"); ASQUEUED = os.environ.get("ASQUEUED", "1"); WOKEFIRST = os.environ.get("WOKEFIRST", "1"); NEWQUEUE = os.environ.get("NEWQUEUE", "1"); UNLOOKED = os.environ.get("UNLOOKED", "1")
OTHERNOW = os.environ.get("OTHERNOW", "1")      # saves that somebody has put here aren't the ones an open question was about
TRACELESS = os.environ.get("TRACELESS", "1")     # for the judge: what a 1.1.1 has only asked about, and is gone, nobody can know
SEENBY = os.environ.get("SEENBY", "1")          # what the version that the saves of a start come from has seen counts as had before, too
# A version of 1.1.1 says nothing of how its contents came about: somebody may have put them there by hand, or its user has just been asked and kept them. So as the one that a start comes from it counts as
# having seen nothing before, unless it was restored from the list. SLEPT111 "all": always. Tried: only when it can be seen that its user was asked (CHOSEN111; "own": its own versions count as seen, too), and only when the device slept.
CHOSEN111 = os.environ.get("CHOSEN111", "1")
OFFHERE = os.environ.get("OFFHERE", "1")        # for the judge: that somebody turned syncing off is about that device, not about its files when somebody carries them elsewhere
OWNBOOK = bool(os.environ.get("OWNBOOK", "1"))  # for the judge: nobody has given up what only the user of another device has, and has told nobody of
FALSEPLAY = os.environ.get("FALSEPLAY", "1")    # for the judge: whoever goes on from a version that says it was played, though its contents were copied in while the game was open and nobody had ever uploaded them, can't know better
WAITLOST = os.environ.get("WAITLOST", "1")      # ... also when what goes up is what waited here, while the cloud has the same contents already
CONFLICT = os.environ.get("CONFLICT", "")       # Steam brings those of another device also when they don't hold what is here: its own question about that has been answered over there
ASIDEUSED = os.environ.get("ASIDEUSED", "1") not in ("", "0")      # what is laid aside tells of used-up numbers, too
BACK111 = os.environ.get("BACK111", "1") not in ("", "0")          # a version that a 1.1.1 has restored from the list is that one under another number: what that one says holds for it, too
SLEPT111 = os.environ.get("SLEPT111", "all")
SLEPTBACK = os.environ.get("SLEPTBACK", "1")    # for the judge: a user on another device of Steam's went back to older saves, that isn't uploaded yet, and Steam put these in while this one slept, unseen. Nobody can know it (written down in 2.8): not wrong. "always": also when it is uploaded by the time these go up
UNTOLD = os.environ.get("UNTOLD", "1")          # for the judge: what was given up on a device that has told nobody of it yet doesn't come along when its saves are carried elsewhere by hand
COPIES = os.environ.get("COPIES", "said")       # what has turned up since a device's last session counts as what Steam may have put in while it slept, also with contents that had been there before: somebody may have gone back to older saves, and what he has played on from them is what Steam puts in. "said" (30 December, 13:35): but for those that clearly haven't been put in the place of the start: uploaded by an updated program, they say what they go on from, and among what they say they have seen there is neither the start, nor one with its contents, nor one that can't be found any more. "1": whatever its contents are; a deck that is played away from home without network, asleep in every session, and a pc that is looked at every day: 29 questions a month instead of 1. "place": the wording of 07:46, which doesn't mind those that can't be found; "seen": nor 1.1.1's and those that say nothing of what they go on from
                                                # (put_in). What the start was chosen over (level) isn't counted when its contents are only a copy of something older, unless somebody has put that in the place of the very contents this session starts from: without this exemption two of Steam's
                                                # by turns are asked 43.7 times a month instead of 9.7. "": the exemption in both places (the wording until 30 December, 07:46); "place": in both places but for those put in their place (07:46 to 08:40)
STEAMOLD = os.environ.get("STEAMOLD", "")      # 2.4, how long a newest one of a device of Steam's stays: "" for ever, "1" as long as it is that device's last, "based" and as long as another device stands at it
ANEW = os.environ.get("ANEW", "")              # also: a program has seen that the saves are gone, and a new game is begun. That goes on from nothing, for sure
COUNTS = os.environ.get("COUNTS", "1")          # 2.3, which are the newest: every line is first put in order by its numbers (`vv`), and only then by what each version says it has seen. So a later one covers an earlier one of the same device's that it doesn't name.
                                                # "1": and a version that would cover all the newest of its line without naming them, or that doesn't name one of the newest that this device has uploaded under its name since a user decided something here, counts under another name of its device (2.2, no. 11, step 8). "tags": the second only when what was decided isn't named (30 December, 10:06 to 10:40). "all": only when it covers all. "covered": or when one that a user has decided on is covered already. "first": never (until step 8). "": only by what they say (this model until 30 December, 09:10)
REMEMBERS = os.environ.get("REMEMBERS", "1")    # what says that it has seen a version with the start's contents that has been cleared out of the cloud, but that this device was at once, counts the same as when that one is still there
PARALLEL = os.environ.get("PARALLEL", "1")      # another of the newest, that has turned up since this device's last session, lies beside the start: then a session that slept doesn't say that it goes on from the start (30 December, 08:14). "short": and says nothing of what had been there before it either
NEARSTEAM = os.environ.get("NEARSTEAM", "all")      # step 8: what Steam may put in while a device sleeps, beside what was newest next to the start: "all" that has turned up since its last session and that the start doesn't hold, whoever's it is. "add": only of devices that Steam keeps ("said": by what each version says, not by whose the device is now). "only", "onlyall": without what was newest
if NEARSTEAM == "none": NEARSTEAM = ""
STEAMREC = os.environ.get("STEAMREC", "also")       # a device that Steam keeps has the contents of an older version only: the names are noted, and what is in the cloud, but not that it is at that one ("newest": nothing is noted, as in step 2; "all": that it is at that one;
                                                    # "before": the same, and what nobody watched goes up as a copy)
if RULES == "noted": STEAMREC = "all"
if RULES == "laid": TOOK = ""
if RULES in ("narrow", "tops"): NEARSTEAM = ""        # without the fourth step of what Steam may have put in while the device slept (from step 8 on); without the second one only that shows
if RULES == "label": NEARSTEAM = "said"                 # only what each version says of whose its device was then, not whose it is by now
if RULES == "givenup": COPIES = ""
if RULES == "wordless": COPIES = "seen"
HIDTOO = os.environ.get("HIDTOO", "1")      # the judge, see passed_over
FIRSTNAME = TRACELESS2 = os.environ.get("NOTRACE", "1"); CHOSE111 = os.environ.get("CHOSE111", ""); WIDESCAR = os.environ.get("WIDESCAR", "1")
UNTOLDSIDE = os.environ.get("UNTOLDSIDE", "1"); STAYS = os.environ.get("STAYS", "1")      # see level()
ORIGIN = os.environ.get("ORIGIN", "1")      # what the start says it was restored or taken from has its contents, also when it is gone (2.8, the second exemption)
ONLYTHERE = os.environ.get("ONLYTHERE", "1")      # the judge, see only_there
SCARCOPIES = os.environ.get("SCARCOPIES", "place")   # the same question for what a user has given up for the start (2.8, the second exemption)
SCARBEFORE = os.environ.get("SCARBEFORE", "")   # a session without evidence because of what was given up for its start writes its `before` too
STEAM111 = os.environ.get("STEAM111", "1")   # a 1.1.1 on a device whose saves Steam keeps never asks and never takes anything (backup_only in run.rs, walked with the real one): "" as if it did
SIDELIST = os.environ.get("SIDELIST", "1")   # what lies beside the history with the contents of the start has to pass the same look as what is in the history: whatever it says it has seen
QUEUED = os.environ.get("QUEUED", "1"); FROMQUEUED = [0]   # a version of this device's own that has gone up, and the program ended before it was noted: the next session goes on from that one
BINNED111 = os.environ.get("BINNED111", "1")   # and when a user has deleted it from there since and this sync has looked into the recycle bin anyway: just the same
MUTE = os.environ.get("MUTE", "1")   # what a 1.1.1 has laid beside the history has no number, and counts as had before all the same: for what goes up with the same contents, and for a start restored from it
KEEP111 = os.environ.get("KEEP111", "1")   # what a 1.1.1 has here and nobody else lies beside the history as soon as it asks, not only when its user takes the other one
THROWNBAD = os.environ.get("THROWNBAD", "")
HIDSIDE = os.environ.get("HIDSIDE", "1")      # judge: what somebody has given up over there and laid beside the history can be seen there, also when no version tells of that decision
ASIDELATE = os.environ.get("ASIDELATE", "1")      # 2.8: what lies beside is looked at once more when a session goes up: laid there since the device last stood level. "same": only with the contents of the start
AGAINSTEAM = os.environ.get("AGAINSTEAM", "1")      # judge: older saves that Steam puts back count as having come back, like those put there by hand
HARDPICK = os.environ.get("HARDPICK", "1")   # a harder judge: whoever picks other saves than those that somebody had gone back to has decided against that, too, and what is played on from these older ones must not go over his choice unasked
YOUNG = os.environ.get("YOUNG", "1")      # 2.3: just taken over from Steam and not in step with the cloud or asked since: what no program has watched from its beginning to its end is no evidence of where these saves come from, also when it happened after that
TAKENCHOSE = os.environ.get("TAKENCHOSE", "1")      # 2.2, no. 11: that the user lets Ludonimbus sync it from now on counts like a decision under this name
TRACEH = os.environ.get("TRACEH", "1")          # for the judge: what a cleared copy of a 1.1.1's would have told can still be seen only where it lies beside the history, or where the version in question says that it has seen it; that somebody plays on with it on another line of versions tells nothing
WOKE6 = os.environ.get("WOKE6", "1")            # for the judge: seen on waking, but nobody has uploaded those yet: then no program can tell whether Steam had put them in or the game had saved before it slept (9.1, no. 6, says so)
PLACED111 = os.environ.get("PLACED111", "1")    # a 1.1.1's version is one that somebody restored or took when the one it names has the same contents: whoever reads can see nothing else (2.3)
NOREC111 = os.environ.get("NOREC111", "1")      # a 1.1.1 that has no record any more and plays offline: the version that waits names nobody at all (walked with the real one), so all the newest are asked about once it is back
WIPEDALL = os.environ.get("WIPEDALL", "1")      # for the judge: what a copy of a 1.1.1's, cleared from beside the history, would have told: also what had been given up on the way there, but only to devices that haven't seen it
OWNWINDOW = os.environ.get("OWNWINDOW", "1")      # for the judge: Steam's own window was answered for older saves that a user had gone back to
ASIDESAME = os.environ.get("ASIDESAME", "all")   # what a 1.1.1 has laid beside the history with the same contents as the start: these had been there, and its user has put something else in their place, or is about to. "" counts only those with other contents; "1" not what it lays there while it only asks
if RULES == "asidesame": ASIDESAME = ""
if RULES == "mute": MUTE = ""
if RULES == "sidelist": SIDELIST = ""
if RULES == "parallel": PARALLEL = ""
if RULES == "onename": COUNTS = "first"
if RULES == "forgets": REMEMBERS = ""
if RULES == "decided": COUNTS = "all"
if RULES == "decidedcovered": COUNTS = "covered"
if RULES == "bylists": COUNTS = ""
if RULES == "wokefirst": WOKEFIRST = ""
if RULES == "asideused": ASIDEUSED = False
if RULES == "back111": BACK111 = False
if RULES == "told111": CHOSEN111 = SLEPT111 = ""        # what a 1.1.1 names is believed
if RULES == "kept111": CHOSEN111 = ""; SLEPT111 = "1"   # ... unless the device slept: taken for played on from what it names, also when its user was asked and kept what was there
if RULES == "slept111": SLEPT111 = ""                   # ... unless it can be seen that its user was asked
if RULES == "parent": WAY = "parent"
if RULES == "newest": START_ = ""
if RULES == "goesup": PUTBACK = ""
START = dict(group=dict(A="l1", B="l1", D="l1", C="l2"), three=dict(A="l1", C="l2", G="l3"), twice=dict(A="l1", B="l1", C="l2", G="l2"),
             old=dict(A="l1", O="l1", C="l2"), player=dict(A="l1", B="l1", S="p"), both=dict(A="l1", O="l1", S="p"), counts=dict(A="l1", B="l2"), steam=dict(A="l1", D="l1", E="l1"), steam2=dict(A="l1", B="l1", D="l1", E="l1"), hand=dict(A="l1", B="l1", C="l1"), oldhand=dict(A="l1", O="l1", B="l1"), oldsteam=dict(A="l1", O="l1", D="l1"), cards=dict(A="l1", B="l1", C="l2'"), fresh=dict(A="l1", B="l1", C="l1"), empty=dict(A="l1", B="l1", C="l1"), freshold=dict(A="l1", O="l1", C="l1"), freshsteam=dict(A="l1", B="l1", D="l1", E="l1"), newold=dict(A="l1", B="l1", O="l1"), steamold=dict(A="l1", O="l1", D="l1", E="l1"), steamlate=dict(A="l1", B="l1", D="l1", E="l1"), taken=dict(A="l1", D="l1", E="l1"), taken2=dict(A="l1", B="l1", D="l1", E="l1"), takenold=dict(A="l1", O="l1", D="l1", E="l1"), takenwas=dict(A="l1", D="l1", E="l1"))[WORLD]
NAMES = tuple(START); NX = {n: i for i, n in enumerate(NAMES)}; F = frozenset; NONE = F(); PLAYS = 3; BACKS = 1; PUTS = arg(6, 0); HANDS = int(WORLD in ("hand", "oldhand", "fresh", "empty", "freshold", "freshsteam", "newold")); CLEARS = arg(7, 0); BINS = arg(8, 0)
LEFT = dict(group=("ABDC", "AC", "BC", "AB", "BD", "C", "B"), three=("ACG", "AC", "AG", "CG", "A", "C", "G"), twice=("ABCG", "AC", "BG", "BC", "AB", "CG", "B", "G"),
            old=("AOC", "AO", "AC", "OC", "A", "O", "C"), player=("ABS", "AB", "AS", "BS", "A", "B", "S"), both=("AOS", "AO", "AS", "OS", "A", "O", "S"), counts=("AB", "A", "B"), steam=("ADE", "AD", "AE", "A", "D"), steam2=("ABDE", "AD", "AE", "BD", "A", "D"), hand=("ABC", "AB", "AC", "A", "C"), oldhand=("ABO", "AO", "AB", "BO", "A", "O", "B"), oldsteam=("ADO", "AO", "AD", "DO", "A", "O", "D"), cards=("ABC", "AB", "AC", "BC", "A", "B", "C"), fresh=("ABC", "AC", "BC", "A", "C"), empty=("ABC", "AC", "BC", "A", "C"), freshold=("AOC", "AO", "AC", "OC", "A", "O", "C"), freshsteam=("ABDE", "AD", "AB", "BD", "A", "B", "D"), newold=("ABO", "AO", "AB", "BO", "A", "O", "B"), steamold=("ADEO", "ADE", "DEO", "AD", "OD", "OE", "A", "D", "O"), steamlate=("ABDE", "AD", "AE", "BD", "A", "D", "E"), taken=("ADE", "AD", "AE", "DE", "A", "D", "E"), takenwas=("ADE", "AD", "AE", "DE", "A", "D", "E"), taken2=("ABDE", "AD", "AE", "BD", "DE", "A", "D", "E"), takenold=("ADEO", "ADE", "DEO", "AD", "OD", "DE", "A", "D", "E"))[WORLD]
NEW = dict(fresh="C", empty="ABC", freshold="C", freshsteam="B", newold="O").get(WORLD, "")                  # who has never synced: with saves of its own, and it isn't known which version they are
STEAM = F("D") if WORLD == "steamlate" else F("DE"); CLICKS = tuple(n for n in NAMES if n not in "DEOS"); TAKES = 1 if WORLD in ("taken", "taken2", "takenold", "takenwas") else 0
WAS = WORLD == "takenwas"                                         # E is on 1.1.1, Steam keeps its saves, and its user goes back to older ones, too
class Bad(Exception): pass
TWINS111 = [0]; OVER111 = [0]; CLAIMS111 = [0]
# 1.1.1 reads its own line only. While two of the newest wait for somebody's answer nothing is put on it (lines.md, rule 8: it would ask, too, and two devices on 1.1.1 would go on asking each
# other), so it can't know what has been chosen elsewhere in the meantime: it takes what its line has. What it had is in the cloud. Such cases are counted here.
WAITING111 = [0]
OPEN = ", known here before the game began: Steam had put in what that one gave up while the device slept, and the game had saved before anybody looked"
ASKED = [0]; ORDERED = [0]; BEHIND = [0, 0]; ALONE = [0]; LISTS = [0, 0]

@functools.lru_cache(None)
def joined(line, files):
    """All lines that are read when one begins with this one: from folder to folder, as the files in them say."""
    out = {line}; todo = [line]
    for l in todo:
        for _, a, b in files:
            if a == l and b not in out: out.add(b); todo.append(b)
    return F(out)

def names(knows):
    """Without what has no name in the cloud: what was played and isn't uploaded (`a3`), and saves nobody knows the origin of (`?`)."""
    return F(x for x in knows if x[0] in "#!")
def between(c, was, all_):
    """The versions with more than `c` on the way to `was`, by name."""
    return {f"#{i}" for i, (x, _) in all_.items() if c < x <= was}
def gone_back_to(w, i):
    """What the version says that a 1.1.1 has restored as this one: 1.1.1 names it, and tells nothing of what that one says. That one itself, too: when it can't be looked up any more nobody
    knows what it said."""
    x = w.x[i]
    if not (len(x) > 6 and x[3] and x[4]): return NONE
    of = [int(j[1:]) for j in x[4] if j[1:].isdigit()]
    return NONE.union(*[w.v[j][2] for j in of if j in w.v and w.v[j][1] == w.v[i][1]], [f"#{j}" for j in of if GONE111 and j not in w.v])
def of_these(w, i, k, on):
    """Whether version i, whose list is k, is one of those that played_on has found: it adds to the list of one that a 1.1.1 has restored what the one says that it was restored from."""
    return k in on or BACK111 and k | gone_back_to(w, i) in on
def played_on(w, d, all_, n):
    """The lists of the versions that hold what the saves here were played on from (d["base"]), and that are that one under another name.
    Somewhere else what was played here since can only have been given up by somebody who had it in hand and put something else in its place. So a
    version with the contents of the start is the start when it says that the start is in it, and when nothing else has turned up in the lines read here
    since the saves were last at hand with nothing unsent:
      in the history: every number it names can be looked up, and has the contents of the start. Not looked at: what was in the lines then (d["there"]),
      and what the start says had been seen before its contents came about (d["prior"]);
      beside it: nothing with other contents, but what this device has put there itself. 1.1.1 gives no number to what it lays beside.
    Nor did its contents come back by hand: it was made from a version with the same contents, or it says that somebody saw them being played. One next to the
    start, which doesn't say that the start is in it, has to say that too. All with the contents of the start that have turned up since are looked at like this,
    not the newest only.
    While the device slept Steam may have put in what others played, and nobody saw it. Then what was newest next to the start when these were last at
    hand (d["near"]) doesn't count as there before.
    Where only the contents of the start are known (Steam brought them, or somebody copied them), the version they come from is looked for first: it
    says of no other with the same contents that it has seen it. When two say so nobody can tell. What had been seen before its contents came about counts like what the start says
    itself. The rest of its list is looked at like anybody's, for that is there because of what a user decided.
    When nobody watched, only a version counts that says it is the very one the saves here were played on from (by its number), and it is looked at
    like after a sleep.
    With the rule `named` a number is no trouble either when what it stands for has the contents of something that was there before, or was played, and
    watched, from something else; and nothing is looked at beside the history."""
    if RULES in ("asks", "hold") or not d["base"]: return []
    if RULES in ("later", "loose", "guess"):
        return [k for c, k in all_.values() if c == d["base"] and (RULES == "guess" or d["chain"]) and (RULES == "loose" or d["lev"] <= k) and not between(c, d["marks"], all_) & k]
    all_ = {i: (c, k | gone_back_to(w, i)) for i, (c, k) in all_.items()} if BACK111 else all_
    those = {i: k for i, (c, k) in all_.items() if c == d["base"] and (RULES == "sideorig" or w.v[i][0][0] != "~")}; same = {f"#{i}" for i, (c, k) in all_.items() if c == d["base"]}; first = []; slept = d["slept"] and RULES != "doze"
    watched = d["chain"] and not (d["again"] and not FEW) and not (ONCE and played_elsewhere(w, n, d))
    if not watched and RULES != "blind" and TOOK and d["marks"] != d["base"] and was_here(w, n, d): return []      # somebody has put them back: maybe the very ones that version was chosen over
    if not watched and RULES != "blind": slept = True; those = {i: k for i, k in those.items() if (w.x[i][2] | NONE.union(*[w.x[int(x[1:])][2] for x in w.x[i][2] if FROM and int(x[1:]) in w.x])) & d["me"]}
    if not watched and RULES not in ("blind", "onlyours") and any(f"#{i}" not in d["me"] | d["mine"] for i in those) and apart_from_us(w, n, d): those = {i: k for i, k in those.items() if f"#{i}" in d["me"] | d["mine"]}
    if RULES == "trust": return [k for k in those.values() if not d["me"] or k & d["me"]]
    if d["me"]:
        if RULES != "mute": those = {i: k for i, k in those.items() if k & d["me"] or SIDE and i in w.v and w.v[i][0][0] != "~" and (says_played(w, i) or made_of_it(w, i))}
    elif RULES == "origin": return list(those.values())
    else:
        first = [i for i, k in those.items() if not seen_by(w, i, k) & {f"#{j}" for j in those if j != i}]
        if ORIG and len([i for i in first if w.v[i][0][0] != "~"]) > 1: return []       # nobody can say which one of them it was
        # What the one these come from has seen was there before: so nobody has played it here since (2.3, "had before").
        if SEENBY and any(w.v[j][1] != d["base"] and (w.v[j][1] == d["marks"] or tuple(sorted(w.v[j][1])) in d["ends"] - d.get("older", NONE)) for i in first for j in map(int, (x[1:] for x in (w.v[i][2] if SEENBY == "list" else seen_before(w, i)) if x[0] == "#" and x[1:].isdigit())) if j in w.v): return []
    if PLAIN:
        mine = d["prior"] if RULES != "listed" and d["me"] else d["start"]
        known = (mine | (d["there"] - put_in(w, n, d, all_) if slept else d["there"])).union(*[original_before(w, i, slept) for i in first])
        odd = [f"#{i}" for i, x in w.v.items() if x[0][0] == "~" and x[0][1:] in lines_of(w, n) and x[1] != d["base"] and f"#{i}" not in known | d["mine"]]
        if odd and RULES != "beside": return []
        # One beside the history with the contents of the start is looked at like one in the history: what it says it has seen has to be known here, or to have these contents. Mostly a number that was used up for something a program had seen
        # there and that was gone by hand before it could be uploaded: only the copy that was laid beside after that tells of it.
        if SIDELIST and any(x[0][0] == "~" and x[0][1:] in lines_of(w, n) and x[1] == d["base"] and f"#{i}" not in known | d["mine"] and {y for y in seen_by(w, i, x[2]) if y[0] == "#"} - known - same - {f"#{j}" for j, v in w.v.items() if v[1] == d["base"]} for i, x in w.v.items()): return []
        # What a user chose the start over isn't in d["prior"]: that has only what had been seen before these contents came about. Where something was
        # given up for these contents, a program put them there: they are not files that somebody has put back by hand.
        own_list = mine.union(*[original_before(w, i, slept) for i in first]); swapped = lambda i: (len(w.x[i]) < 4 or not w.x[i][3]) and not says_played(w, i)
        odd = {f"#{i}" for i in all_ if RULES != "byhand" and all_[i][0] == d["base"] and swapped(i) and {x for x in all_[i][1] if x[0] == "#"} - own_list - same}
        if not THIRD: odd = {f"#{i}" for i in all_ if RULES != "byhand" and all_[i][0] == d["base"] and w.v[i][0][0] != "~" and swapped(i) and i not in first}
        if SIDE and d["me"] and RULES != "mute": odd = odd | {f"#{i}" for i in all_ if all_[i][0] == d["base"] and w.v[i][0][0] != "~" and not all_[i][1] & d["me"] and not says_played(w, i) and not made_of_it(w, i)}
        out = [k for i, k in those.items() for s_ in [seen_by(w, i, k)] if (RULES == "history" or not {x for x in s_ if x[0] == "#"} - known - same) and not (s_ & odd) - known]
        if out and RULES not in ("beside", "binned"):
            # What a user has deleted from beside the history stays in the recycle bin for 30 days. Looked at only here, when all the rest is fine; what is
            # there then is noted with the others (seen_all), or it would be asked about every time.
            d["bin"] = True
            if any(l in lines_of(w, n) and c != d["base"] and f"#{i}" not in known | d["mine"] for i, l, c, _ in w.bin): return []
        return out
    known = (d["start"] | same | (d["there"] - put_in(w, n, d, all_) if slept and RULES != "asleep" else d["there"])).union(*[seen_before(w, i) for i in first])
    like = {c for i, (c, k) in all_.items() if f"#{i}" in known}
    known = known.union([f"#{i}" for i, (c, k) in all_.items() if c in like], *[w.x[i][1] for i in all_ if not slept])
    return [k for k in those.values() if not {x for x in k if x[0] == "#"} - known]
def goes_on(c, c2, k2, all_):
    """Rule `reads` only: told from outside, by the contents."""
    was = c.union(*[from_(x) for x in c if "<" in x]); return c == c2 or c2 < was and not between(c2, was, all_) & k2

def says_played(w, i):
    """Whether that version says that somebody saw its contents being played on from the version it names."""
    x = w.x[i]
    if not PLAYED or len(x) < 6 or not x[4]: return False
    return (x[0] is None or bool(x[4] & x[0])) and (PLAYED != "said" or x[5])
def made_of_it(w, i):
    """Whether it names one with the same contents as the one it was made from: in the program, by going back to that one or by taking it. That one has
    to pass for itself."""
    return bool(MADE) and len(w.x[i]) > 3 and w.x[i][3]
def laid_aside(w, n, marks, lines):
    """Whether these contents lie beside the history: somebody gave them up. With BIN also when they were deleted from there and this device knows it."""
    d = w.d[n]; mine = d["knows"] | d["there"]
    return any(x[0][0] == "~" and x[0][1:] in lines and x[1] == marks for x in w.v.values()) or bool(BIN) and any(c == marks and l in lines and f"#{i}" in mine for i, l, c, _ in w.bin)
def had_elsewhere(w, n, d, i):
    """Another device's version i has what is in hand. ONCE: 1 it was played there when it says so; `in` also when something is in it that isn't in what
    was played on from here: then it can't have come from this session; `sync` also always when Ludonimbus syncs this device: only Steam could have brought
    what was played here there before; `any` always."""
    if f"#{i}" in d["mine"]: return False
    if says_played(w, i) or ONCE == "any" or ONCE == "sync" and n not in w.steam: return True
    if ONCE not in ("in", "sync"): return False
    like = {j for j, v in w.v.items() if v[1] == d["base"] or tuple(sorted(v[1])) in d["ends"]}      # the start, and what waits here from the sessions since: Steam may have brought each of them there
    known = {f"#{i}"} | {f"#{j}" for j in like} | (d["start"] if LISTED else seen_at_start(w, n))
    return bool({x for x in w.v[i][2] if x[0] == "#"} - known)
def seen_at_start(w, n):
    """What had been seen before the contents of the start came about, not what a user chose them over. Where only the contents are known, what the original says."""
    d = w.d[n]
    if d["me"]: return d["prior"]
    same = {f"#{i}" for i, v in w.v.items() if v[1] == d["base"]}; return NONE.union(*[seen_before(w, i) for i, v in w.v.items() if v[1] == d["base"] and v[0] in lines_of(w, n) and not (v[2] & same) - {f"#{i}"}])
def is_past(w, n, marks, took=False):
    """The game itself goes back and forth: a small one has a few kinds of saves only. Seen from the versions the start was played on from, each from the one
    before it: they were like this once, were something else, and came back to it. What a user went back to, or chose, names one with the same contents and is no
    coming back; what a user chose it over isn't on that way. So it is the way the contents have come: a copy that was put there for somebody else is the one it is a copy of, and
    where nobody can say, with the first one of a 1.1.1, it ends. Who was asked and goes on with older saves goes on from the last one: that counts as coming back to them. FEW: `once` had it been enough that they were like this once: too much, for then saves put back by
    hand while the game is open pass as well."""
    if not FEW or FEW == "took" and not took: return False      # `took`: only for a version that says it is the very one these were played on from
    d = w.d[n]; ids = [int(x[1:]) for x in (d["me"] or [f"#{i}" for i, v in w.v.items() if v[1] == d["base"]]) if x[1:].isdigit()]; was = []; first = []
    while ids:                                                      # of several names for one, the last: that is the version it was at
        i = max(ids)
        if i not in w.v: break
        if not was or was[-1] != w.v[i][1]: was.append(w.v[i][1]); first.append(i)
        else: first[-1] = i
        ids = [int(x[1:]) for x in (w.x[i][4] if len(w.x[i]) > 4 else ()) if x[0] == "#" and x[1:].isdigit() and int(x[1:]) < i]
    # Who says that they came back to it by themselves: not a 1.1.1. `proof`: none of its versions do, and one goes on past them. `own`: only not when it names
    # another device's version, which is also what was newest when it had lost its record: with that one it ends.
    of_111 = lambda i: RULES != "vouch" and len(w.x[i]) == 7      # copies that were put there for somebody else have five
    if WAY == "own":
        end = next((k for k, i in enumerate(first) if was[k] == marks and of_111(i) and w.x[i][-1] is True and len(w.x[i]) == 7), None)
        if end is not None: was = was[:end + 1]
    if WAY == "skip" and FEW != "once": out = any(was[k] == marks and not (of_111(first[k]) and w.x[first[k]][-1] is True and len(w.x[first[k]]) == 7) and marks in was[k + 2:] for k in range(len(was)))
    elif WAY == "proof" and FEW != "once": out = any(was[k] == marks and not of_111(first[k]) and marks in was[k + 2:] for k in range(len(was)))
    else: out = was.count(marks) > (0 if FEW == "once" else 1)
    if START_ and FEW != "once": out = out and was.count(was[0]) > 1      # and what is replaced has been there before, too, with something else in between: nothing new is ever replaced that way
    PASTS[0] += out; return out
def really(w, n, marks):
    """For the judge: older saves pass as those of a game that comes back to them, and nobody is asked. What they replace must have been there before, left, and
    come back, and so must they: by the game itself or by somebody's hand (`again`: every time that happened). A copy, a choice, one put back from the list are no coming back."""
    d = w.d[n]; ids = [int(x[1:]) for x in d["me"] if x[1:].isdigit() and int(x[1:]) in w.v]; base = w.v[max(ids)][1] if ids else d["base"]; FALSE[0] += 1; FALSE[2] += marks not in w.truly or base not in w.truly
    new, never = w.again.count(base) < 1, w.again.count(marks) < 2
    if new or never:
        FALSE[1] += 1
        if STRICT: bad(f"{n}: older saves were taken for a small game's, and {'what they replaced had never been there before' if new else 'it had never come back to them'}")
def carried_back(w, d, marks):
    """Steam puts back what this device had before what it stands at: somebody had gone back to that elsewhere, and hasn't uploaded it. Once this one uploads it, it looks as if the saves had come back to it, like those put there by hand."""
    at_ = [int(x[1:]) for x in d["me"] if x[1:].isdigit()]; return (marks,) if AGAINSTEAM and at_ and any(v[1] == marks and i < max(at_) and v[0][0] != "~" for i, v in w.v.items()) else ()
def let_through(w, n, d):
    """Those of the contents that count as had before (was_here) and pass because the game comes back to them."""
    mine = lines_of(w, n); return [c for c in {d["marks"]} | {F(x) for x in d["ends"]} if is_past(w, n, c, True) and (any(v[1] == c and (f"#{i}" in d["knows"] or f"#{i}" in d["there"] or v[0] in mine and had_elsewhere(w, n, d, i)) for i, v in w.v.items()) or laid_aside(w, n, c, mine))]
def way_of(w, n):
    """What this device's saves have been one after the other, by the versions they went on from: a small game comes back to that by itself."""
    d = w.d[n]; ids = d["me"]; out = {}
    while ids:
        i = max(int(x[1:]) for x in ids if x[1:].isdigit()) if any(x[1:].isdigit() for x in ids) else -1
        if i not in w.v: break
        out[w.v[i][1]] = i; ids = [x for x in (w.x[i][4] if len(w.x[i]) > 4 else ()) if x[0] == "#" and x[1:].isdigit() and int(x[1:]) < i]
    return [(i, w.v[i]) for i in out.values()]
def played_elsewhere(w, n, d):
    """Whether another version with what is in hand, or with what an earlier session since the start ended with, shows that it was played there: one content is
    played only once, so these were copied in while the game was open. Looked at when they are compared, for that one may have been uploaded later."""
    return any(c != d["base"] and not is_past(w, n, c) and any(v[1] == c and v[0][0] != "~" and had_elsewhere(w, n, d, i) for i, v in w.v.items() if v[0] in lines_of(w, n))
               for c in ({d["marks"]} | {F(x) for x in d["ends"]} if RULES != "lastonly" else {d["marks"]}))
def was_here(w, n, d):
    """Whether what is in hand was in the line already when these were last at hand with nothing unsent, or lies beside the history."""
    mine = lines_of(w, n); later = lambda i, v: RULES != "putback" and v[0] in mine and had_elsewhere(w, n, d, i)
    return any(not is_past(w, n, c, True) and (any(v[1] == c and (f"#{i}" in d["knows"] or f"#{i}" in d["there"] or later(i, v)) for i, v in w.v.items()) or laid_aside(w, n, c, mine))
               for c in {d["marks"]} | ({F(x) for x in d["ends"]} if RULES != "putback" else set()))
def apart_from_us(w, n, d):
    """Whether what is in hand, or what an earlier session since the start ended with, is on a line that this device doesn't read, or was deleted from one: who
    keeps to himself brings his saves over by hand. Looked at only before somebody else's version is taken for the start and nobody has watched."""
    mine = lines_of(w, n); cs = {d["marks"]} | {F(x) for x in d["ends"]}
    return any(v[1] in cs and v[0].lstrip("~") not in mine for v in w.v.values()) or any(c in cs and l not in mine for i, l, c, _ in w.bin)
def put_back(w, n, here, lines):
    """What is in hand was in the lines before, no program has watched how it came back, and it isn't the newest: an older version that somebody has put here (2.2)."""
    d = w.d[n]; return bool(PUTBACK) and n not in w.steam and not d["chain"] and d["sawit"] != d["marks"] and bool(d["me"]) and any(f"#{i}" in d["knows"] or f"#{i}" in d["there"] for i in here) and not any(w.v[h][1] == d["marks"] for h in w.heads(lines))
def what_waited(w, n, lines):
    """The device was offline when these were played: they wait as a version of their own, and go up although the same contents are there by now."""
    d = w.d[n]; moved = d["woke"]
    if WOKEFIRST and RULES != "asleep": woken(w, n, {**w.known(lines), **w.beside(lines)})
    moved = moved and not d["woke"]; here = {i: k for i, (c, k) in ({**w.known(lines), **w.beside(lines, bool(MUTE))} if n not in w.steam or d["chain"] else w.known(lines)).items() if c == d["marks"]}      # also when only a copy of them was given up elsewhere: that was no answer to a question asked here
    if RULES == "alike" and not d["me"]: return False
    if n in w.steam and STEAMREC != "before" and not d["chain"]: return False      # nobody watched it: these are what the cloud has already, no progress of its own
    if put_back(w, n, here, lines): return False
    if not here or not any(x[0] not in "#!?" for x in d["knows"]): return False         # only what was played or copied in, not what Steam has just brought
    all_ = {**w.known(lines), **w.beside(lines)}; on = played_on(w, d, all_, n); watched = d["chain"] and "?" not in d["knows"]; list_ = names(d["knows"]).union(*on)
    d["gone"] = d["gone"].union(*[w.v[i][4] for i in here if f"#{i}" in list_ and i in w.v]) - d["own"]      # for the book: the very same saves, and it says that it knows that one
    if moved: told_there(w, d, on, all_)
    if d["slept"]: w.excused = w.excused | nobody_told(w, d, lines)
    for h in w.heads(lines):      # for the book, as in put(): Steam has put other saves in and nobody saw it, and this one says to 1.1.1 that it goes on from what was here before
        _, c_, k_, own_, lost_ = w.v[h]
        if k_ <= list_ and not c_ <= d["marks"] and (CONFLICT or SLEPTBACK and d["slept"]) and c_ - d["marks"] <= w.excused: d["gone"] = (d["gone"] | own_ | lost_) - d["own"]; w.excused = w.excused | own_ | lost_
    own = (list_ | d["mine"]) if d["before"] is None else d["before"]; came_back = any(f"#{i}" in list_ or THERE and f"#{i}" in d["there"] for i in here); copies = NONE.union(*[seen_before(w, i) for i in here])
    new_here = watched and not d["again"] and not d["slept"] and not came_back and not (BESIDE and laid_aside(w, n, d["marks"], lines)) and not any(had_elsewhere(w, n, d, i) if ONCE else says_played(w, i) for i in here)      # one content is played only once: whoever has it from the other can't say so
    is_own = BEFORE != "copy" and new_here
    if d["lost"] and UPLOST and WAITLOST: list_ = list_ | {f"#{n}.{max(w.v)}"}; d["knows"] = d["knows"] | {f"#{n}.{max(w.v)}"}; d["lost"] = False; d["left"] = ()      # as in put(): what was here before that, seen and never uploaded, uses up a number
    i = max(w.v) + 1; w.v[i] = (d["line"], d["marks"], (list_.union(*here.values()) if NAMED else list_) | {f"#{i}"}, d["own"], d["gone"]); d["mine"] = d["mine"] | {f"#{i}"}; d["unsent"] = False; d["knows"] = d["knows"] | ({f"#{i}"} if COUNTS else NONE); counted(w, n, i)      # its number was noted here before it went up, so it is known here even when the program ends right after that
    w.x[i] = (without_used(n, own, w.v[i][2]) if is_own else NONE if BEFORE == "empty" and not came_back else copies, NONE, NONE, bool(d["me"]) and d["base"] == d["marks"], d["stood"], new_here); DUPS[0] += 1; DUPS[1] += is_own; DUPS[2] += watched; return True

def from_queued(w, n, e):
    """A version of its own had gone up, and the program ended before it could note it (its number had been noted before that): what is in hand is that one. So a session that begins now goes on
    from that one (2.3: what is still queued is a start like any other, and it is recognised first), not from where the session before it began."""
    if not QUEUED or n in w.old or e["chain"] and e["base"] == e["marks"]: return
    own = [i for i, v in w.v.items() if v[1] == e["marks"] and f"#{i}" in e["mine"] and f"#{i}" in e["knows"] and f"#{i}" not in e["me"] | e["there"]]
    if own: i = max(own); FROMQUEUED[0] += 1; e.update(base=e["marks"], me=F([f"#{i}"]), stood=F([f"#{i}"]), start=w.v[i][2], knows=w.v[i][2], chain=True, slept=False, woke=None, ends=NONE, older=NONE, past=e["there"] | {f"#{i}"}, prior=seen_before(w, i), scar=NONE)
def seen_before(w, i):
    """What that version says had been seen before its contents came about: that can't have been played on from them. Without a word about it, all
    of its list, for then nothing was added to it by what a user decided."""
    b = w.x[i][0]
    if GONE111 and len(w.x[i]) > 6 and w.x[i][3] and w.x[i][4] and not any(j[1:].isdigit() and int(j[1:]) in w.v for j in w.x[i][4]): b = NONE      # restored by a 1.1.1 from one that can't be looked up any more: nobody knows what had been seen before that one
    return w.v[i][2] if b is None or RULES == "whole" else F([f"#{i}"]) if RULES == "every" else b | {f"#{i}"}
def original_before(w, i, slept=False):
    """The same, of the version that a start comes from of which only the contents are known. A 1.1.1 doesn't say how its contents came about."""
    if (SLEPT111 == "all" or SLEPT111 and slept) and len(w.x[i]) > 6 and not w.x[i][3]: return F([f"#{i}"])
    b = seen_before(w, i); more = {x for x in w.v[i][2] if x[0] == "#"} - (b if CHOSEN111 != "own" else NONE.union(*[w.v[int(x[1:])][2] for x in w.x[i][4] if x[1:].isdigit() and int(x[1:]) in w.v]) if len(w.x[i]) > 6 else b) - {f"#{i}"}
    return F([f"#{i}"]) if CHOSEN111 and len(w.x[i]) > 6 and more and not w.x[i][3] else b
def sign(w, n, i):
    """What a new version says of itself besides its list. The run: from which one of this device's on each was played, and watched, from one that
    its list names."""
    d = w.d[n]; ok = d["chain"] and d["me"] and (not d["slept"] or RULES == "doze") and n not in w.old
    d["run"] = d["run"] | {f"#{i}"} if ok else NONE; d["mine"] = d["mine"] | {f"#{i}"}
    w.x[i] = (without_used(n, None if RULES == "outside" and not d["before"] and not d["chain"] else d["before"], w.v[i][2]), d["run"], d["same"])
def without_used(n, before, all_):
    """A number that this device has used up for something nobody else can see stands in what its versions have seen, and never in what had been seen before (2.3)."""
    if not USEDUP or not any(x.startswith(f"#{n}.") for x in all_): return before
    return F(x for x in (all_ if before is None else before) if not x.startswith(f"#{n}."))

def tops(all_):
    """One is over another when it knows that one, and all that was settled there."""
    return tuple(sorted(a for a, k in all_ if not any(b != a and k <= k2 and not (k2 <= k and b < a) for b, k2 in all_)))

@functools.lru_cache(300000)
def closed(u):
    """What each one's list says. With the rule `reads` it also knows what the list of a version says whose contents it goes on from."""
    if RULES != "reads": return {a: k for a, (c, k) in u}
    top = tops([(a, k) for a, (c, k) in u]); more = {a: k for a, (c, k) in u}; of = dict(u)
    while True:
        new = {a: more[a].union(*[more[b] for b in top if goes_on(c, of[b][0], more[b], of)]) if a in top else k for a, (c, k) in u}
        if new == more: return new
        more = new

@functools.lru_cache(300000)
def newest_of(u):
    more = closed(u); top = tops([(a, k) for a, (c, k) in u])
    return tops([(a, more[a]) for a in top])

if RULES == "source": GONE111 = ""            # one that a 1.1.1 has restored counts as what it was restored from even when that one is gone
if RULES == "unnumbered": ASIDE111 = ""       # what a 1.1.1 has laid beside the history isn't looked at for a session that slept
DEATHS = int(os.environ.get("DEATHS", "1") or 1)          # how many times a new game can be begun after the one before is gone, too: a game that deletes its save when the character dies
HELD = os.environ.get("HELD", "")          # others: the reviewer's other wording (30 December, 12:31): a game begun anew that another device has in one of its versions isn't in between either. Not taken: with two of Steam's by turns and a game that deletes its save they pile up
TAKENBETWEEN = os.environ.get("TAKENBETWEEN", "")          # a harder judge: a game begun anew that another device has chosen, or gone on with, must not be gone over either
ONEBY = os.environ.get("ONEBY", "")          # the question shows one of several newest at a time, as the window does until step 13
if RULES == "ownlast": LUDONAME = ""          # a device of Ludonimbus's covers its own last one by the numbers when it goes on from an older one

class W:
    """v: id -> (line, marks, knows, own, gone), the line with a ~ in front when it is kept beside the history; `own` and `gone` are the book the rules can't see: what is in it, also that somebody
    kept it by going off, and what a user has given up on the way there. gave, kept: also in the book: which saves were chosen, and what for them; which saves somebody kept. files: (number, line, the other line), in the folder of the first. recs: what each
    copy's own file in the cloud says: its line, and, for the book only, when it went off. done: the switches turned. old: who runs 1.1.1, or
    is a Switch; put: how often one was put back on 1.1.1; hands: from whom to whom somebody copied saves by hand.
    x: id -> what the version says of itself besides (sign): what had been seen before its contents came about, None when that is all of its list; and
    which of its device's up to it were played, and watched, from one that its list names. cleared: how many were cleared out of the cloud.
    In d, base: the contents these were played on from, that is, the last ones that were here before anything was played that isn't uploaded; me: the
    names of the version those are, none when only the contents are known; start: the list of it; there: every version there was in the lines when the saves here were last seen without
    anything unsent in them; chain: a program has watched all that was played since then; before, run: what the next version will say of itself; mine: the names of all that this
    device uploaded; near: which others of `there` nobody had seen yet; slept: Steam keeps it, and it slept in a session since then; woke: what was seen on waking, if it wasn't what the game had saved; hidden: for the judge only: Steam put
    something in and nobody saw it; the names that were known here then; swap: for the judge only: the saves were lost and begun anew, or copied in by hand,
    and nobody saw it. at: for 1.1.1 only: the version in state.json, and its contents. unsent: for the judge only: there is something here that this
    device has never uploaded. was: after something that no program has looked at yet (a copy
    by hand, a game nobody watched): how it was just after that, and when a program last looked. excused: for the judge only: what somebody had in hand or
    had wished for, and what was gone over because nobody could know better (nobody_knows). past111: for the judge only: what a 1.1.1 on a device of Steam's has gone over. wide: the versions uploaded there: their numbers cover more than they name."""
    __slots__ = ("claims", "v", "x", "files", "asked", "recs", "d", "plays", "late", "done", "gave", "kept", "went", "old", "put", "hands", "cleared", "bin", "excused", "truly", "again", "forgot", "steam", "ludo", "false", "taken", "c", "cnt", "hid", "chose", "asking", "past111", "wide", "orig", "wiped")
    def __init__(s):
        s.v = {}; at = {}; no = {}
        for i, l in enumerate(sorted(set(START.values()))): m = F([l]); s.v[i] = (l, m, F([f"#{i}"]), m, NONE); at[l] = m; no[l] = f"#{i}"
        if WORLD == "counts":
            m = F(["l1", "b0"]); s.v = {0: ("l1", at["l1"], F(["#0", "#1"] if RULES == "names" else ["#0"]), at["l1"], NONE), 1: ("l2", m, F(["#1"]), m, NONE)}; at["l2"] = m; no["l2"] = "#1"
        s.old = F(n for n in NAMES if n in "OS" + "E" * (WORLD == "takenwas")); s.put = 0; s.hands = (); s.cleared = 0; s.bin = (); s.x = {i: (None, NONE, NONE) for i in s.v}
        s.files = NONE; s.asked = {}; s.plays = 0; s.late = 0; s.done = s.went = (); s.gave = s.kept = s.excused = s.truly = NONE; s.again = (); s.forgot = 0; s.steam = STEAM; s.ludo = s.false = s.taken = NONE
        s.recs = {n: (START[n], NONE) for n in NAMES}
        s.d = {n: dict(line=START[n], marks=at[START[n]], knows=F([no[START[n]]]), own=at[START[n]], base=at[START[n]], lev=F([no[START[n]]]), me=F([no[START[n]]]), start=F([no[START[n]]]), there=F(f"#{i}" for i, x in s.v.items() if x[0] == START[n]), chain=True, swap=False, at=None, before=None, run=NONE, mine=NONE, near=NONE, past=F([no[START[n]]]), slept=False, woke=None, hidden=NONE, same=NONE, gone=NONE, offs=NONE, saw=NONE, back=False, came=at[START[n]], scar=NONE, prior=NONE, bin=False,
                       view=tuple(START[m] for m in NAMES), want=None, asked=None, todo=None, doing=None, over=NONE, was=None, mid=None, ends=NONE, older=NONE, again=False, lost=False, left=(), sawit=None, last=NONE, stood=F([no[START[n]]]), pos=(F([no[START[n]]]), at[START[n]]), unsent=False, only=False, st=0, anc=F([0]), sy=(0, at[START[n]]), hid=NONE, hid2=NONE, hid3=NONE, young=False, byhand=NONE, was_at=NONE, orig=()) for n in NAMES}
        for n in NAMES:
            if n == "O" or n in s.old and n == "E": s.d[n]["at"] = (int(no[START[n]][1:]), at[START[n]])
        for n in NEW:
            m = F([f"{n.lower()}0~"]); s.d[n].update(marks=m, own=m, knows=m, base=NONE, lev=NONE, me=NONE, start=NONE, there=NONE, stood=NONE, past=NONE, came=NONE, chain=False, pos=None, unsent=n not in s.old, **(dict(at=(-2 if WAY in NAMED_ or FORGET else -1, NONE)) if n in s.old else {}))
        if WORLD == "empty": m = F(["x"]); s.v = {0: ("x", m, F(["#0"]), m, NONE)}
        s.c = {i: (x[0], F(("*", 0, j) for j, y in s.v.items() if y[0] == x[0] and f"#{j}" in x[2]) | {("*", 0, i)}, ("*", 0, i)) for i, x in s.v.items()}; s.cnt = {n: (0,) for n in NAMES}; s.hid = s.chose = s.asking = s.past111 = s.wide = s.claims = s.orig = s.wiped = NONE
    def key(s):
        m = lambda x: tuple(sorted(x)); q = lambda x: m(x) if isinstance(x, F) else x
        return (tuple((i, l) + tuple(m(x) for x in r) + tuple(map(q, s.x[i])) for i, (l, *r) in sorted(s.v.items())), m(s.files), tuple(sorted(s.chose)), m(s.asking), tuple(sorted(map(m, s.past111))), m(s.wide), m(s.orig), m(s.wiped), tuple(sorted((a, m(b)) for a, b in s.claims)), s.cleared, tuple(sorted(s.asked.items())), tuple((l, m(b)) for l, b in s.recs.values()), s.done, tuple(sorted((m(a), m(b)) for a, b in s.gave)), tuple(sorted((a, m(b), m(c)) for a, b, c in s.kept)), s.plays, s.late, s.went, m(s.old), s.put, s.forgot, m(s.steam), m(s.taken), tuple((i, tuple(sorted(c[1]))) for i, c in sorted(s.c.items()) if i in s.v) if COUNTS else 0, (tuple(sorted(s.cnt.items())), tuple(sorted(map(m, s.hid)))) if COUNTS else 0, s.hands, tuple((i, l, m(c)) + (1,) * k for i, l, c, k in s.bin),
                tuple(tuple(tuple(q(y) for y in x) if k == "doing" and x else q(x) if k != "was" else hash(x) for k, x in d.items()) for d in s.d.values()))
    def copy(s):
        t = W.__new__(W); t.v = dict(s.v); t.x = dict(s.x); t.c = dict(s.c); t.cnt = dict(s.cnt); t.hid = s.hid; t.chose = s.chose; t.asking = s.asking; t.recs = dict(s.recs); t.asked = dict(s.asked)
        for k in ("files", "plays", "late", "done", "gave", "kept", "went", "old", "put", "hands", "cleared", "bin", "excused", "truly", "again", "forgot", "steam", "ludo", "false", "taken", "past111", "wide", "claims", "orig", "wiped"): setattr(t, k, getattr(s, k))
        t.d = {n: dict(d) for n, d in s.d.items()}; return t
    def on(s, lines): return {i: (x[1], x[2]) for i, x in s.v.items() if x[0] in lines}
    def beside(s, lines, all_=False): return {i: (x[1], x[2]) for i, x in s.v.items() if x[0][0] == "~" and x[0][1:] in lines and (all_ or f"#{i}" in x[2])}
    def heads(s, lines):
        u = s.on(lines)
        if COUNTS: first = {l: s.by_number(l) for l in {s.v[i][0] for i in u}}; u = {i: x for i, x in u.items() if i in first[s.v[i][0]]}
        return newest_of(tuple(u.items()))
    def by_number(s, line, but=-1):
        """The newest of one line as 1.1.1 has it: by the numbers alone."""
        these = tuple((i, s.c[i][1]) for i, x in s.v.items() if x[0] == line and i != but); return first_of(these) if len(these) > 1 else [i for i, _ in these]
    def known(s, lines): u = s.on(lines); more = closed(tuple(u.items())); return {i: (c, more[i]) for i, (c, k) in u.items()}

def real(w, n): return n in w.old and n != "S"
@functools.lru_cache(100000)
def first_of(these):
    """Of those (id, numbers) the ones that no other covers."""
    return tuple(i for i, c in these if not any(c < d for _, d in these))
@functools.lru_cache(10000)
def upto(n, name, m): return F((n, name, x) for x in range(1, m + 1))
RENAMED = [0, 0]; COVERED = [0]
AGAIN = [0]
def from_(x):
    """What had been here before that game was begun: the token names it, a game begun before that one in brackets."""
    out = [""]; deep = 0
    for a in x[x.index("<") + 1:]:
        deep += (a == "(") - (a == ")")
        if a == "|" and not deep: out.append("")
        else: out[-1] += a
    return [y[1:-1] if y[:1] == "(" else y for y in out]
def begun_with(marks): return "|".join(f"({x})" if "<" in x else x for x in sorted(marks))
def anewed(n, marks, before): return RULES != "begun" and any("^<" in x and x[0].upper() == n and x not in before for x in marks)      # a program has seen, after those, that this device's saves were gone
def counted(w, n, i):
    """The numbers of a new version on its line: those of what its list names there, and this device's next one. Has it numbers over all the newest there and doesn't name one of them, then its device counts on under another
    name (2.2, no. 11). A 1.1.1 has no list: whatever its numbers cover counts as named by it."""
    if not COUNTS: return
    l, marks, k, own, gone = w.v[i]; old = real(w, n); named = lambda j: w.v[j][2] <= k if j in w.v else f"#{j}" in k; has = NONE.union(*[x[1] for j, x in w.c.items() if x[0] == l and j != i and named(j)])
    top = w.by_number(l, i); cnt = w.cnt[n]; name = 0 if old else len(cnt) - 1; c = has | upto(n, name, cnt[name] + 1)
    decided = lambda h: F(x for x in w.v[h][2] - k if x[0] == "!" and x[:4] != "!off")      # what a user has decided there, and this one doesn't name
    first = RULES != "begun" and any("^<" in x and x[0].upper() == n and not any(x in w.v[j][1] for j, y in w.c.items() if y[2][0] == n and j != i and j in w.v) for x in marks)      # the first one since a program saw that the saves here were gone
    x_ = w.v.pop(i); wide = w.heads(lines_of(w, n)) if not old else (); w.v[i] = x_      # the newest of all that is read together: a choice made on another line counts, too, before it is told on this one
    looks_played = lambda h: any(("mid", int(x[1:])) in w.chose for x in w.v[h][2] if x[0] == "#" and x[1:].isdigit())      # for the judge: it goes on from saves that were copied in while the game was open, and nobody can tell that from playing on
    held = ANEW != "all" and (n, name, "anew") in w.chose and any(w.c[h][2][0] == n and w.c[h][2][1] != name and not named(h) and (h in wide or RULES == "heldline") for h in top)      # this name was begun because the saves were gone, and what was left then is still among the newest: one at a time, or a game that deletes its saves when somebody dies piles them up
    if held and HELD == "others": here_ = {f"#{j}" for j, x in w.c.items() if x[2][:2] == (n, name)}; held = not any(w.c[j][2][0] not in (n, "*") and x[2] & here_ for j, x in w.v.items() if j in w.c)
    over = [h for h in top if w.c[h][1] <= c and not named(h)]; mine = [h for h in top if w.c[h][2][:2] == (n, name) and not named(h) and (decided(h) if COUNTS == "tags" else (n, name) in w.chose and not (held and RULES == "heldall") or LUDONAME and n not in w.steam and not first and not (held and RULES == "heldname") or first and not held)]      # also where it isn't covered yet: this device's next number covers its own part, and whoever names both this and the rest covers it all
    if COUNTS != "first" and not old and (over and all(w.c[h][1] <= c for h in top) or COUNTS in ("1", "tags") and mine or COUNTS == "covered" and any(map(decided, over))):
        name += 1; cnt += (0,); c = has | upto(n, name, 1); RENAMED[0] += 1; RENAMED[1] = max(RENAMED[1], name)
        if first or RULES == "heldname" and LUDONAME and mine and n not in w.steam and (n, name - 1) not in w.chose: w.chose = w.chose | {(n, name, "anew")}
    w.cnt[n] = cnt[:name] + (cnt[name] + 1,) + cnt[name + 1:]; w.c[i] = (l, c, (n, name, cnt[name] + 1))
    if not old and held and first and ANEW != "all": w.hid = w.hid | {w.v[h][2] for h in top if w.c[h][2][:2] == (n, name) and not named(h) and not (w.c[h][1] <= c) and any("^<" in x for x in w.v[h][1]) and anewed(n, marks, w.v[h][1]) and not looks_played(h)}      # for the judge: a new game in between two losses that isn't covered yet, for somebody else has named it since. Whoever names this one and that somebody's covers it, and it is in the history like the others in between
    if not old and n not in w.steam and not first and RULES != "heldback" and (w.d[n]["sawit"] is not None or not w.d[n]["chain"] or w.d[n]["swap"]): w.chose = w.chose | {(n, name)}      # no program has watched how these came about, or one has, and the session ended with saves that had been there before: somebody may have put them back by hand. That counts like a decision, or the next time that the saves are gone the new game goes over what was played on from them. Not on a device of Steam's, where Steam does that all the time
    if (n, -1) in w.chose: w.chose = w.chose - {(n, -1)} | {(n, name)}      # a user has decided something here, or this is a copy for another line: from this one on all that go up under this name are told apart
    if old and not (STEAM111 and n in w.steam):
        its_own = by_its_way(w, n); more = NONE.union(*[x[2] for j, x in w.v.items() if x[0] == l and j != i and w.c[j][1] <= c]) - k
        if more:
            left = NONE.union(*[x[3] | x[4] for j, x in w.v.items() if x[0] == l and j != i and w.c[j][1] <= c and w.c[j][2][0] == n and not x[2] <= k]) - own      # for the judge: it counts on under its first name, and what the newer program had left beside under that one is gone over (9.1, the third group)
            w.v[i] = (l, marks, k if its_own else k | more, own, gone | left); w.d[n]["knows"] = w.d[n]["knows"] if its_own else w.d[n]["knows"] | more; w.d[n]["gone"] = w.d[n]["gone"] | (left - w.d[n]["own"]); w.excused = w.excused | left
    if old: return
    for h in top:
        if w.c[h][1] <= c and not named(h):      # a later one of the same device's doesn't name it: that device had it in its hands, and Steam has put others there since, or somebody by hand. Nobody is asked about it from now on; it stays in the history
            by = w.c[h][2][0]
            if any("^<" in x and x[0].upper() == n for x in marks) and not any("^<" in x for x in w.v[h][1]) and by == n and not (held and (n in w.steam and w.c[h][2][:2] == (n, name) or looks_played(h) or any(j == h for j, _ in w.false))) and w.v[h][3] - own - gone and not any(w.v[h][1] <= w.v[j][1] for l_ in {x[0] for x in w.c.values()} for j in w.by_number(l_) if j not in (i, h)): bad(f"{n}: a new game covers what was here before by the numbers, and nobody is told of it")
            if not (by in w.old and any(j in w.c and w.c[j][2][0] == by and w.c[j][2][2] > w.c[h][2][2] for j in (int(x[1:]) for x in k if x[0] == "#" and x[1:].isdigit()))) and decided(h) - NONE.union(*[w.v[j][2] for l_ in {x[0] for x in w.c.values()} for j in w.by_number(l_) if j != i]): bad(f"{n}: covers what a user has decided on {by} by the numbers, and says nothing of it")      # nobody will be shown it any more: no other of the newest tells of it either
            if FIRSTNAME and any(j in w.c and w.c[j][2][:2] == w.c[h][2][:2] and w.c[j][2][2] > w.c[h][2][2] and (by in w.old or len(w.x.get(j, ())) > 6) for j in (int(x[1:]) for x in k if x[0] == "#" and x[1:].isdigit())):      # for the judge: that device had left it beside, and has gone on counting under its first name since, on 1.1.1. Whoever goes on from that one covers it, too (9.1, no. 21)
                w.excused = w.excused | (w.v[h][3] | w.v[h][4]) - own; w.d[n]["gone"] = w.d[n]["gone"] | (w.v[h][3] | w.v[h][4]) - w.d[n]["own"]; l_, m_, k_, o_, g_ = w.v[i]; w.v[i] = (l_, m_, k_, o_, g_ | (w.v[h][3] | w.v[h][4]) - o_)
            if w.v[h][2] in w.hid: continue
            if w.v[h][1] <= marks: continue      # the same progress a second time: it was stopped just after it had uploaded that
            COVERED[0] += 1; w.hid = w.hid | {w.v[h][2]}
            if TAKENBETWEEN and by == n and w.v[h][3] - own - gone and not any(w.v[h][1] <= w.v[j][1] for l_ in {x[0] for x in w.c.values()} for j in w.by_number(l_) if j not in (i, h)):
                mine_ = {f"#{j}" for j, x in w.c.items() if x[2][:2] == (n, w.c[h][2][1]) and j != i}; others = [j for j, x in w.v.items() if j in w.c and w.c[j][2][0] not in (n, "*") and x[2] & mine_]
                if TAKENBETWEEN == "gone on" and others or TAKENBETWEEN == "chosen" and any(t[:5] in ("took-", "kept-") and t[5] != n for t in w.v[h][3]): bad(f"{n}: covers a game that another device has {TAKENBETWEEN}")
            if (any("^<" in x for x in w.v[h][1]) or held and (looks_played(h) or any(j == h for j, _ in w.false))) and anewed(n, marks, w.v[h][1]) and (old or any(w.c[j][2][0] == n and w.c[j][2][1] != w.c[i][2][1] for j in w.heads(lines_of(w, n)) if j != i)): AGAIN[0] += 1; continue      # begun anew, gone again, begun anew: the one from before the first time is kept, those in between are in the history
            if any(j not in (i, h) and f"#{j}" in k and w.v[h][1] <= w.v[j][1] for j in w.v): continue      # it names a later one that holds all of it: whoever has decided about that one has decided about this one, too
            if any(w.v[h][1] <= w.v[j][1] for j in w.heads(lines_of(w, n)) if j not in (i, h)): continue      # another one of the newest holds all of it, and that one is listed
            if by == n and n in w.taken and any(j not in (i, h) and f"#{j}" in k and y[2][:2] == w.c[h][2][:2] and y[2][2] > w.c[h][2][2] for j, y in w.c.items()): continue      # while it was Steam's it had uploaded a later one that says nothing of this one: Steam had put others there. Its own later one stands over it (2.2, no. 11), and only because that one says nothing of where it comes from do the two lie side by side until somebody names both
            if by == n and n not in w.steam or by not in w.steam and by not in w.taken and (by == "*" or f"#{h}" not in w.d[by]["byhand"]): bad(f"{n}: covers one of {by} by the numbers and says nothing of it: {sorted(w.v[h][1] - marks)}")      # nobody has changed anything there past the programs
def old_fields(w, n):
    """What state.json says while the new version is there, for the day that 1.1.1 is put back: the newest version of the copy's own line that is in
    these saves or was passed over for them, and what that one holds. Whatever else is here, 1.1.1 then takes for played on from it. None
    such: a name that isn't in the cloud and no contents, and 1.1.1 asks."""
    d = w.d[n]; own = {i: (x[1], x[2]) for i, x in w.v.items() if x[0] == d["line"]}
    if RULES == "oldsame":
        same = [i for i, (c, k) in own.items() if c == d["marks"]]
        if same: return max(same), d["marks"]
    known = {i: x for i, x in own.items() if f"#{i}" in d["knows"]}
    top = newest_of(tuple(known.items())) if known else ()
    was = unseen(d)[0]; wait = (was["left"] if NEWQUEUE else ()) + ((as_new(was),) if NEWQUEUE and any(x[0] not in "#!?" for x in was["knows"]) or chose(w, was) else ())      # what the new version has seen being played and hasn't uploaded waits in the queue, where 1.1.1 finds it: as it was when a program last looked
    if not top: return -1, NONE, *(["waits", wait] if wait else [])
    i = next((i for i in top if known[i][0] == d["marks"]), top[-1]); return i, known[i][0], *(["waits", wait] if wait else [])
def chose(w, d): return any(x[0] == "!" and x[:4] != "!off" and not any(x in v[2] for v in w.v.values()) for x in d["knows"])     # a choice of the user's that no version tells of yet
def as_is(d): return d["marks"], d["knows"], d["own"], d["gone"]
def as_new(d): return "N", tuple((k, x) for k, x in d.items() if k not in ("was", "left"))
def send_waiting(w, n, u):
    """What waited on a 1.1.1 are archives: they go up with the contents they were made of, one after the other, whatever has been put here since. Those that the new
    version has made say what the new version says: 1.1.1 sends them as they are."""
    d = w.d[n]; all_ = d["at"][3] if len(d["at"]) > 3 and ASQUEUED else (as_is(d),); d["at"] = d["at"][:2]; mine = NONE
    for k, was in enumerate(all_):
        now = as_is(d); keep = {k: d[k] for k in ("chain", "swap", "unsent", "sawit", "mid", "again", "lost", "left", "before", "same", "last")}
        if was[0] == "N":
            e = dict(was[1], was=None, left=(), asked=None); e["knows"] = e["knows"] | F(x for j in mine if not anewed(n, e["marks"], w.v[int(j[1:])][1]) for x in (j, *(y for y in w.v[int(j[1:])][2] if y.startswith(f"#{n}.")))); w.d[n] = e; old = w.old; w.old = old - {n}; put(w, n, e["line"], u, asked=True); w.old = old; w.d[n] = d; i = max(w.v); mine = mine | {f"#{i}"}; d["mine"] = d["mine"] | mine
            same = d["marks"] == w.v[i][1]; d["marks"] = w.v[i][1]; now_at(w, d, i)
            if same: continue
        else:
            if was[0] == now[0] and k == len(all_) - 1: put(w, n, d["line"], u, asked=True, waits=True); return
            d.update(marks=was[0], knows=was[1] | mine, own=was[2], gone=was[3]); put(w, n, d["line"], u, asked=True, waits=True); mine = mine | {f"#{max(w.v)}"}
        d.update(marks=now[0], own=now[2], gone=now[3], knows=now[1] | mine, **keep)
def untold(w, d, prior_):
    """For the judge: 1.1.1 has seen these and written nothing down. Put other saves there by hand, and nothing anywhere tells of these (design 2.3, the first of the four kinds)."""
    if prior_ and not any(v[1] == d["marks"] for v in w.v.values()):
        x = dict(prior_[1]); x = dict(d, was=None, asked=None, **{k: x[k] for k in ("marks", "own", "gone", "came", "swap", "chain", "mid", "ends", "unsent", "sawit", "again", "last", "lost")}, knows=x["knows"] | names(d["knows"])); d["was"] = (state_of(d), state_of(x), prior_[2])
def new_name(w, n):
    """Just updated: what 1.1.1 uploaded under this name and isn't known as this device's own, somebody else may have (2.2, nos. 1 and 2)."""
    if COUNTS in ("1", "tags") and any((n, 0, x) in c[1] for j, c in w.c.items() for x in (w.cnt[n][0],) if x and f"#{j}" not in w.d[n]["knows"] and not any((n, 0, x) in w.c[h][1] and f"#{h}" in w.d[n]["knows"] for h in w.c)): w.cnt[n] += (0,)
    w.chose = w.chose | {(n, len(w.cnt[n]) - 1)}                # nobody has noted whether a user had decided something under this name: as if so
def by_111(w, n):
    """What 1.1.1 does, as its `decide` has it: it reads its own line only, and goes by the version in state.json and by whether these are still its
    contents. A question is asked here only: nobody else sees that there is something."""
    d = w.d[n]; u = F([d["line"]]); prior_ = d["was"] if TRACELESS and d["was"] and d["was"][0] == state_of(d) else None; aware(w, n, u)
    if len(d["at"]) > 2: send_waiting(w, n, u); untold(w, d, prior_); yield "uploaded what waited"      # and ended there: what is in hand has left no trace
    hs = w.heads(u); at, was = d["at"]
    if hs and one(w, hs) and w.v[hs[0]][1] == d["marks"]:
        if at not in hs: now_at(w, d, hs[-1])
        return
    changed = was != d["marks"]; within = any(f"#{at}" in w.v[h][2] or COUNTS and at in w.c and w.c[at][0] == d["line"] and w.c[at][1] <= w.c[h][1] for h in hs)
    if at == -2:                                                    # no record: saves that equal a version of its line are that one
        same = [i for i, x in w.v.items() if x[0] == d["line"] and x[1] == d["marks"]]; changed = not same; within = any(f"#{i}" in w.v[h][2] or COUNTS and w.c[i][1] <= w.c[h][1] for i in same for h in hs)
        if same and within and one(w, hs): d["own"] = w.v[same[-1]][3]; d["gone"] = w.v[same[-1]][4]      # for the book: that is how 1.1.1 is, it takes them for that version and goes on to the newest. Not where it asks
    if STEAM111 and n in w.steam:                                    # Steam decides which saves are current there. A newer one in the cloud is left where it is; what differs goes up over all the newest, without a question and without a copy of anything (#367)
        if changed or not hs or not one(w, hs) or not within: put(w, n, d["line"], u); yield "uploaded"
        else: untold(w, d, prior_)
        return
    if hs and not (one(w, hs) and (at in hs if changed else within)):
        if KEEP111 and changed: mute_copy(w, n, True)      # after playing, or in the background: "make sure the new local saves reach the cloud right away even though the user still has to choose" (session.rs, conflict)
        d["asked"] = tuple(hs)
        untold(w, d, prior_)      # it only asks
        return
    if changed or not hs: put(w, n, d["line"], u); yield "uploaded"
    else: take(w, n, hs[-1:], w.known(u), (), hs); now_at(w, d, hs[-1]); yield "taken"
def mute_copy(w, n, asking=False):
    """1.1.1 lays the saves here beside the history, unless the line has these contents already: no number, and what it says it was at tells nothing
    of where these come from."""
    d = w.d[n]
    if any(x[1] == d["marks"] and x[0].lstrip("~") == d["line"] for x in w.v.values()): return
    w.v[(i := max(w.v) + 1)] = ("~" + d["line"], d["marks"], NONE, d["own"], d["gone"]); w.x[i] = (NONE, NONE, NONE); w.asking = w.asking | (F([f"#{i}"]) if asking else NONE)      # the version says why it was laid there: `conflict-keep` while its user is asked, `pre-restore` when he has taken another one
def only_here(w, n, i):
    """1.1.1 puts that version here and tells nobody: what was here lies beside the history, which nobody asks about."""
    mute_copy(w, n); d = w.d[n]; _, c, _, own, gone = w.v[i]; d["gone"] = (told_of(w, d["marks"], d["own"], d["gone"], OWNBOOK) | gone) - own; d["own"] = own; d["marks"] = d["came"] = c; d["knows"] = NONE; w.gave = w.gave | {(c, d["gone"])}; now_at(w, d, i)
def now_at(w, d, i): d["at"] = (i, w.v[i][1]); d["knows"] = d["knows"] | w.v[i][2]; d["base"] = d["marks"]; d["me"] = d["stood"] = F([f"#{i}"]); d["start"] = w.v[i][2]; d["chain"] = True; d["swap"] = False

def lines_of(w, n):
    d = w.d[n]; return F([d["line"]]) if n in w.old else joined(d["line"], w.files)
def reads(w, n): return lines_of(w, n) - (w.d[n]["over"] if RULES in ("unread", "daily") else NONE)

def told_of(w, marks, own, gone, alone=False):
    """What the user of these saves has in them or has seen and given up: also what was given up for saves they were played on from."""
    return own.union(gone, *[g for x, g in w.gave if x <= marks and not alone], [t for t, x, lost in w.kept if x <= marks and not lost & marks])
def wished(own): return F(t for t in own if t[:5] != "took-")
def undoes(w, marks, own, gone, theirs, ex=NONE):
    """Somebody chose those saves in place of others, and these have the others in them without anybody having been told."""
    kept = F(x for x in own if x[:5] == "kept-") if HARDPICK else NONE      # these saves come from there: somebody had gone back to them, and whoever chose others since has decided against that. Not where all that he chose is in these, too: then they go on from his
    back = {t for t, x, lost in w.kept if t in theirs and (lost & (marks if x <= marks else marks | kept)) - (w.excused if TAKES and CONFLICT else NONE) - ex}
    return bool(back - told_of(w, marks, own, gone))

def bad(what): raise Bad(what)
UNSEEN = [0]; THROWN = [0]; OLDER = [0]
def nobody_knows(w, d, c, own, lost, wrong=True):
    """For the judge: while the game was open somebody copied in saves that no program had ever uploaded or kept. They look like something played here,
    from what was here before. Whatever goes over the newest because of that can't be known by anybody (design 2.3, the first of the four kinds). The same
    kind: they did lie beside the history, and a user has deleted them from there. Counted by itself, for the bin is there to be read, only nobody does (the text says why).
    And: they were uploaded only to lines that this device doesn't read, for nobody has turned on syncing with those."""
    mine = joined(d["line"], w.files)
    if not d["mid"] or not c <= d["marks"] | d["mid"][1] or any(v[1] == d["mid"][0] and v[0].lstrip("~") in mine for v in w.v.values()): return False
    thrown = any(x == d["mid"][0] for _, _, x, _ in w.bin)
    if thrown and THROWNBAD: return False      # to show what the look into the recycle bin is for (2.3, no. 3): then what a user has deleted from beside isn't excused
    d["gone"] = (d["gone"] | own | lost) - d["own"]; w.excused = w.excused | own | lost; UNSEEN[0] += wrong; THROWN[0] += wrong and thrown; return True
def told_there(w, d, on, all_):
    """For the judge: seen on waking, so these really are what was played on from. What somebody had given up for them, and has told (this session knows that version), is given up here, too."""
    d["gone"] = d["gone"].union(*[told_of(w, w.v[i][1], w.v[i][3], w.v[i][4], OWNBOOK) for i, (c, k) in all_.items() if c == d["base"] and of_these(w, i, k, on)]) - d["own"]
def nobody_told(w, d, lines):
    """For the judge: this device slept, Steam put other saves in, and what had been here before that was given up over there by a user of whose decision no version in these lines tells."""
    if not SLEPTBACK or not d["slept"]: return NONE
    told_ = NONE.union(*[v[2] for v in w.v.values() if v[0] in lines]); seen_ = NONE.union(*[v[1] | v[3] for i, v in w.v.items() if v[0][0] == "~" and v[0][1:] in lines and f"#{i}" not in told_ | d["past"]]) if HIDSIDE else NONE      # but it can be seen when it has been laid beside the history since, and nobody says that he has seen that
    return d["hid"] - seen_ - (NONE if SLEPTBACK == "always" or any(not any(x in v[2] for v in w.v.values()) for x in d.get("hidnew", NONE)) else NONE.union(*[v[4] for v in w.v.values() if v[0].lstrip("~") in lines])) | F(y for x, y in d["hid3"] if not any(x in v[1] | v[4] for v in w.v.values() if v[0] in lines))      # or the saves were gone over there and a new game was begun, also one given up again since, and neither that one nor the decision is in these lines yet: beside the history it says nothing
def put(w, n, line, over, asked=False, waits=False, parent=None, origin=None):
    """The saves here as a new version. over: the lines whose newest versions it goes on from or beside."""
    d = w.d[n]; mid_ = bool(d["mid"]); says = names(d["knows"]); d["back"] = d["unsent"] = d["young"] = False; seen = d["chain"] and not d["slept"] and "?" not in d["knows"] and n not in w.old and any(x[0] not in "#!?" for x in d["knows"]) and not d["again"]
    if real(w, n) and not waits:                                    # by its own line only: the one it went on from, and all the newest when nothing or nobody is against it
        says = NONE.union(*[w.v[h][2] for h in w.heads(over)], *[w.v[i][2] for i in [d["at"][0]] if i in w.v], [x for x in says if x[0] == "!" and asked])
    elif NOREC111 and real(w, n) and waits and d["at"][0] == -2: says = NONE
    if STEAM111 and real(w, n) and (n in w.steam or n in w.taken) and (not asked or waits) and d["at"][0] in w.v and not w.v[d["at"][0]][1] <= d["marks"]:      # for the judge: Steam has put other saves in, and a 1.1.1 says all the same that these go on from the version it was last in step with. Nobody can see that (3.4), so whoever is at that one goes on with these
        CLAIMS111[0] += 1; _, _, _, own_, lost_ = w.v[d["at"][0]]; d["gone"] = (d["gone"] | own_ | lost_) - d["own"]; w.excused = w.excused | own_ | lost_
    put_in_ = d["marks"] - w.v[d["at"][0]][1] - F(x for x in d["knows"] if x[0] not in "#!?") if STEAM111 and real(w, n) and n in STEAM and parent is None and d["at"][0] in w.v else NONE      # for the judge: what Steam has put into a device on 1.1.1, which says all the same that it goes on from its last one: somebody may have given that up, and whoever goes by what it says gets it back unasked (9.1, no. 16)
    if not asked:
        stay = NONE.union(*[w.v[h][3] for h in w.heads(over) if not w.v[h][2] <= says])      # somebody's choice that another of the newest still carries isn't gone over: that one stays beside this, and is asked about
        passed = NONE
        for h in w.heads(over):
            _, c, k, own, lost = w.v[h]
            if not k <= says: continue
            over_it = not c <= d["marks"] and not wished(own) <= told_of(w, d["marks"], d["own"], d["gone"]); back = undoes(w, d["marks"], d["own"], d["gone"], own - stay, NONE.union(*[x for j, x in w.claims if f"#{j}" in d["knows"]]))
            if back and not over_it and not undoes(w, d["marks"], d["own"], d["gone"], own - stay, traceless(w, d, over, k).union(*[x for j, x in w.claims if f"#{j}" in d["knows"]])): d["gone"] = (d["gone"] | own | lost) - d["own"]; w.excused = w.excused | own | lost; continue
            if over_it and not back and any(j != h and c <= w.v[j][1] and not w.v[j][2] <= says for j in w.heads(over)): continue      # the same saves stay among the newest under another number: whoever has them is asked
            if (over_it or back) and STEAM111 and real(w, n) and n in w.steam: w.past111 = w.past111 | {k}; OVER111[0] += 1; continue      # nobody will be shown that one any more, and only an update of that device helps (3.4). Whoever has it in hand has to be asked all the same
            if nobody_knows(w, d, c, own, lost, over_it or back): continue
            if (over_it or back) and real(w, n) and not waits and d["at"][0] != h and d["at"][0] in w.heads(over) and w.v[d["at"][0]][1] == c:      # 1.1.1 itself: two of the newest with the same contents are one to it, and it was at the other. Only a newer 1.1.1 would help
                TWINS111[0] += 1; d["gone"] = (d["gone"] | own | lost) - d["own"]; w.excused = w.excused | own | lost; continue
            if over_it and d["slept"]: w.excused = w.excused | nobody_told(w, d, over)
            if over_it and (CONFLICT or SLEPTBACK and d["slept"]) and c - d["marks"] <= w.excused: d["gone"] = (d["gone"] | own | lost) - d["own"]; w.excused = w.excused | own | lost; continue
            if back and SLEPTBACK and d["slept"] and not c <= d["marks"] and c - d["marks"] <= nobody_told(w, d, over): d["gone"] = (d["gone"] | own | lost) - d["own"]; w.excused = w.excused | own | lost; continue      # the same where somebody has just chosen what had been given up over there: what he gave up for it was put in by Steam (9.1, no. 6)
            hid2_ = NONE.union(*[x for m_, x, was_ in d["hid2"] if (was_ is None or not d["woke"]) and (was_ or not any(v[1] == F(m_) for v in w.v.values() if v[0].lstrip("~") in over))])      # or nobody has uploaded those yet: then no program can tell what Steam has put in
            if back and CONFLICT and d["slept"] and hid2_ and not undoes(w, d["marks"] - hid2_, d["own"] - hid2_ if OWNWINDOW else d["own"], d["gone"], own - stay): OLDER[0] += 1; d["gone"] = (d["gone"] | own | lost) - d["own"]; w.excused = w.excused | own | lost; continue
            if over_it: bad(f"{n}: went over the newest without asking: {sorted(c - d['marks'])}")
            if back: raise Bad(f"{n}: went over what somebody had gone back to" + OPEN * (f"#{h}" in d["hidden"]))
            passed = passed | lost | (NONE if c <= d["marks"] else own)      # these were gone, and somebody began anew: what had been chosen there is given up with them. And what somebody else had given up for the saves these were played on from: whoever is asked about this one has been told of it, too
        d["gone"] = (d["gone"] | passed) - d["own"]                 # for the book: what was given up for that one is given up with it
    if d["lost"] and UPLOST and not real(w, n):                     # a program has seen something here that was never uploaded, and it is gone: a number is used up for it, also when what took its place goes up as something new
        says = says | {f"#{n}.{max(w.v)}"}; d["lost"] = False; d["left"] = ()
    if d["orig"] and not real(w, n) and F(d["orig"][1]) == d["marks"]: w.orig = w.orig | {(max(w.v) + 1, d["orig"][0])}
    placed = d["came"] == d["marks"] if real(w, n) else parent is not None or bool(d["me"]) and d["base"] == d["marks"] and not d["last"]; d["came"] = d["marks"]       # the first one after going off names none
    newest_ = max(w.heads(over), default=-1) if real(w, n) or WAY == "parent" else -1
    i = max(w.v) + 1
    if seen and d["mid"] and not any(v[1] == d["mid"][0] for v in w.v.values()) or any((f"#{j}" in says or j == origin) and m_ == d["marks"] for j, m_ in w.false): w.false = w.false | {(i, d["marks"])}
    w.v[i] = (line, d["marks"], says | {f"#{i}"}, d["own"], d["gone"]); d["knows"] = names(d["knows"]) | says | {f"#{i}"}; counted(w, n, i)
    if put_in_: w.claims = w.claims | {(i, put_in_)}
    if by_its_way(w, n): its_way(w, n, i, parent)
    if mid_ and seen: w.chose = w.chose | {("mid", i)}      # for the judge only: copied in while the game was open, from where no program reads, and it goes up as played on (9.1, no. 8)
    d["lev"] = d["knows"]; sign(w, n, i)
    if real(w, n) and not waits:
        # 1.1.1 says nothing of that. Who reads takes what the one it goes on from says, and all that this device uploaded before; when that one is gone,
        # what the one before it of this device's says. Of an older one put back: only what that one said. When that one has seen none of this device's:
        # nothing, for the first time 1.1.1 also names the one that the user did not want.
        p = d["at"][0] if parent is None else parent; own = sorted(int(x[1:]) for x in d["mine"] if x != f"#{i}"); left = [j for j in own if j in w.v]
        if p not in w.v and parent is None and left: p = left[-1]
        if d["at"][0] == -2 and parent is None and not waits: p = newest_      # without a record it names what was newest then
        if WAY == "parent" and p not in w.v: p = newest_
        if d["at"][0] == -2 and parent is None and asked and p in w.v and w.v[p][2] & d["mine"] - {f"#{i}"}: w.false = w.false | {(i, d["marks"])}      # 1.1.1 has lost its record: it names what its user has just been asked about, and that looks as if it had been played on from
        had = w.v[p][2] if p in w.v else NONE; knows_own = bool(had & (d["mine"] - {f"#{i}"})); w.x[i] = (None if RULES == "oldall" else (seen_before(w, p) if BACK111 and p in w.v else had) if parent is not None else had | d["mine"] if had & (d["mine"] - {f"#{i}"}) else NONE, NONE, F([f"#{origin}"]) if FROM and origin is not None else NONE)
    if PLACED111 and real(w, n) and parent is None: q_ = d["at"][0] if waits else p; placed = q_ in w.v and w.v[q_][1] == d["marks"]
    w.x[i] = w.x[i][:3] + ((placed, F([f"#{d['at'][0]}"]) if d["at"][0] in w.v else NONE, False, f"#{d['at'][0]}" not in d["mine"]) if real(w, n) and waits and WAY in NAMED_ else (placed,) if real(w, n) and (waits or WAY == "stop") else (placed, F([f"#{p}"]) if p in w.v and (parent is not None or knows_own or (WAY == "parent" or WAY in NAMED_)) else NONE, False, f"#{p}" not in d["mine"]) if real(w, n) else (placed, F([f"#{newest_}"]) if WAY == "parent" and placed and newest_ >= 0 else d["last"] or d["stood"], seen))
    if d["last"] and asked and origin is None: w.truly = w.truly | {d["marks"]}      # for the book: the user says that these are played on
    d["last"] = NONE
    if real(w, n): now_at(w, d, i)
    else:
        # What Steam can't put in later on: all that was there before this session began, for what others have played since comes from after it; and this one.
        past = d["there"] if d["marks"] != d["base"] or RULES == "keepspast" else None; level(w, d, over)
        if past is not None: d["past"] = d["there"] if RULES == "upload" else past if RULES == "itself" else past | {f"#{i}"}

def by_its_way(w, n):
    """Whose versions are read by the one they name. That goes for everybody on 1.1.1 (2.3). As long as Ludonimbus syncs all of these their users have been asked about whatever their numbers cover, so here all of that counts as named, as a shorter way to say the same: it asks less often than the real one, and nothing goes wrong all the same.
    Not any more once one of them is a device of Steam's."""
    return bool(STEAM111 and real(w, n) and (n in w.steam or w.wide))
def its_way(w, n, i, parent):
    """What a version says has gone into it that a 1.1.1 has uploaded. On a device of Steam's its numbers cover all that was newest then, and nobody there had been asked about any of it. So whoever reads goes by the version it names and by what that one says (2.3):
    not by the first one of its device, nor by the first after its record was lost, for these name what was newest at the time; and where the one it names has been cleared away, by the one its device had uploaded before that, as long as the numbers show nothing new of anybody else's in between."""
    d = w.d[n]; line, marks, k, own, gone = w.v[i]; mine = d["mine"] - {f"#{i}"}; p = d["at"][0] if parent is None else parent
    if p not in w.v and parent is None:
        left = [j for j in sorted(int(x[1:]) for x in mine) if j in w.v and j in w.c and w.c[j][0] == line]; p = left[-1] if left and p != -2 and F(x for x in w.c[i][1] if x[0] != n) <= w.c[left[-1]][1] else -1
    had = w.v[p][2] if p in w.v else NONE; had = had if parent is not None or had & mine else NONE
    w.v[i] = (line, marks, had | {f"#{i}"} | F(x for x in k if x[0] == "!" and x[-1] == "~" and parent is not None), own, gone); d["knows"] = w.v[i][2]; w.wide = w.wide | {i}
    if n in w.steam: w.past111 = w.past111 | {v[2] for j, v in w.v.items() if j != i and v[0] == line and w.c[j][1] <= w.c[i][1] and not v[2] <= w.v[i][2]}      # for the judge: all that its numbers cover, also what was covered already by one of those
def by_numbers(w, i): return F(f"#{j}" for j, c in w.c.items() if j != i and c[0] == w.c[i][0] and c[1] <= w.c[i][1]) if i in w.c else NONE
def seen_by(w, i, k):
    """What a version has seen, for whoever has to know what somebody may have given up for it. A 1.1.1 says that by its numbers only, and that may be more than was ever there: then one question too many is asked (2.3)."""
    return k | F(f"#{j}" for j, c in w.c.items() if j != i and c[0] == w.c[i][0] and c[1] <= w.c[i][1]) if i in w.wide else k

def level(w, d, lines, knows=None, had=NONE):
    """The saves here are what a version in the cloud holds, and the lines have just been read: nothing here is unsent. had: what this device
    knows itself to have been seen before these contents came about."""
    told_ = NONE.union(*[v[2] for v in w.v.values() if v[0] in lines]) if UNTOLDSIDE and RULES != "untoldside" else None      # what the versions in the history say they have seen. What lies beside it and isn't among that: laid there by a 1.1.1, or by a newer program whose user's decision hasn't been uploaded yet (a 1.1.1 lays nothing there that is there already, and doesn't say so)
    kept_ = F(x for x in d["scar"] if x[0] == "#" and x[1:].isdigit() and not (int(x[1:]) in w.v and w.v[int(x[1:])][0].lstrip("~") in lines)) if STAYS and RULES != "stays" and d["base"] == d["marks"] else NONE      # the start is the same as last time: what it had been chosen over stays that, also when it isn't there any more
    aside_ = {i: v[1] for i, v in w.v.items() if v[0][0] == "~" and v[0][1:] in lines and (not v[2] if told_ is None else f"#{i}" not in told_)}      # what 1.1.1s have laid beside: no number. Also what a user has deleted from there since, when this sync has looked into the recycle bin anyway (d["bin"]): from then on it counts as there before
    if d["bin"] and BINNED111: aside_.update((i, c) for i, l, c, mute in w.bin if (mute if told_ is None else f"#{i}" not in told_) and l in lines)
    d["swap"] = False; d["sawit"] = None; d["only"] = False; d["before"] = had.union(*[seen_before(w, i) for i, x in w.v.items() if x[1] == d["marks"] and x[0].lstrip("~") in lines]); d["slept"] = False; d["woke"] = None; d["hidden"] = d["same"] = NONE
    d["young"] = False; d["base"] = d["marks"]; d["start"] = names(d["knows"] if knows is None else knows); d["chain"] = True; d["ends"] = d["older"] = NONE; d["again"] = False; d["lost"] = False; d["left"] = (); seen_all(w, d, lines); stands(w, d, lines)
    d["scar"] = NONE
    d["prior"] = NONE.union(*[seen_before(w, i) for i, x in w.v.items() if x[1] == d["marks"] and f"#{i}" in d["start"]])
    d["me"] = d["stood"] = F(f"#{i}" for i, x in w.v.items() if x[1] == d["marks"] and f"#{i}" in d["start"])
    if REMEMBERS: d["was_at"] = d["was_at"] | {(x, d["marks"]) for x in d["me"]}
    all_ = {i: x[2] for i, x in w.v.items() if x[0].lstrip("~") in lines}; d["near"] = F(f"#{i}" for i in all_ if not any(j != i and f"#{i}" in k for j, k in all_.items())) - d["start"]
    if PLAIN:
        # A copy of something older that is in these saves is nothing else: it isn't noted, and what it says it has seen isn't either.
        had_ = {w.v[i][1] for i in all_ if f"#{i}" in d["start"]}; new = lambda xs: F(x for x in xs if x[0] == "#" and x not in d["start"] and (RULES == "copies" or not x[1:].isdigit() or int(x[1:]) not in w.v or w.v[int(x[1:])][1] not in had_))
        d["near"] = new(d["near"])
        if RULES != "tops":
            # What those say they have seen, too: Steam puts it in along with them, and what somebody elsewhere has given up may be the one before. And whatever lies there with the contents of one of these.
            d["near"] = d["near"] | new(NONE.union(*[seen_by(w, int(x[1:]), all_[int(x[1:])]) for x in d["near"]])); like_ = {w.v[int(x[1:])][1] for x in d["near"] if x[1:].isdigit() and int(x[1:]) in w.v}
            d["near"] = d["near"] | F(f"#{i}" for i in all_ if w.v[i][1] in like_ and f"#{i}" not in d["start"])
    if SCAR and (d["me"] or MUTE and pending(w, d) and any(x[0][0] == "~" and x[0][1:] in lines and not x[2] and x[1] == d["marks"] for x in w.v.values())):      # what these saves were chosen over. Also when they were restored from what a 1.1.1 has laid beside (no number, so no name) and haven't gone up yet
        d["scar"] = d["start"].union(*[seen_by(w, int(x[1:]), NONE) for x in d["me"]]).difference(*[seen_before(w, int(x[1:])) for x in d["me"]])
        if WIDESCAR and RULES != "widescar":      # what was given up for these may have been uploaded by a 1.1.1: what that one had seen, by its numbers, was given up along with it
            d["scar"] = d["scar"].union(*[by_numbers(w, int(x[1:])) for x in d["scar"] if x[0] == "#" and x[1:].isdigit() and int(x[1:]) in w.v and len(w.x[int(x[1:])]) > 6]).difference(*[seen_before(w, int(x[1:])) for x in d["me"]])
        if ASIDE111: d["scar"] = d["scar"] | F(f"#{i}" for i, c in aside_.items() if c != d["marks"])      # a 1.1.1 lays what its user doesn't want beside the history without a number, so no list can tell of it
        if SCAR == "new":                                           # only what is news to this device since its last session here: Steam puts in nothing older
            old = d["past"].union(d["me"], *[seen_before(w, int(x[1:])) for x in d["me"]]); like = {v[1] for i, v in w.v.items() if f"#{i}" in old}
            d["scar"] = F(x for x in d["scar"] - old if x[0] == "#" and not (x[1:].isdigit() and int(x[1:]) not in w.v and aside_.get(int(x[1:])) in like) and not (x[1:].isdigit() and int(x[1:]) in w.v and w.v[int(x[1:])][1] in like and not (COPIES and in_its_place(w, int(x[1:]), d["marks"], all_ if SCARCOPIES == "gone" else w.v, d["me"].union(same_as(w, d["me"]), (x_ for x_, m_ in d["was_at"] if m_ == d["marks"])), d["past"].union(d["mine"]) if SCARCOPIES == "gone" else old, "seen" if SCARCOPIES == "gone" else SCARCOPIES))))
        if ASIDE111 and ASIDESAME: d["scar"] = d["scar"] | F(f"#{i}" for i, c in aside_.items() if c == d["marks"] and f"#{i}" not in d["past"] and (ASIDESAME == "all" or f"#{i}" not in w.asking))
        if CHOSE111 and RULES != "chose111": d["scar"] = d["scar"] | F(f"#{i}" for i, x in w.v.items() if x[0] in lines and x[1] == d["marks"] and len(w.x[i]) > 6 and w.x[i][3] and f"#{i}" not in d["past"])
        d["scar"] = d["scar"] | kept_      # and with the same contents as these: they had been there, and a 1.1.1 has put something else in their place without being able to say so. Only what this device itself had seen before its last session is older than that (others say of everything with these contents that it had been there before)
def lies_beside(w, d, u):
    """The start (or something with the same contents) is one of the newest, and beside it lies another one that has turned up since this device's last session here began. Then nobody can say which of them a session goes
    on from in which Steam may have put something in; and whoever says that he goes on from the start goes over it unasked. What the other one holds doesn't matter: this device has never seen it, so its user is asked in any case."""
    hs = w.heads(u); return bool(PARALLEL and NEARSTEAM and d["base"]) and any(w.v[h][1] == d["base"] for h in hs) and any(w.v[h][1] != d["base"] and f"#{h}" not in d["past"] for h in hs)
def same_as(w, me):
    """The numbers that the start itself says it has the contents of: restored from that one, or taken from it. Known also when that one can't be looked up any more."""
    out, todo = NONE, set(me) if ORIGIN and RULES != "sameas" else set()
    while todo:
        j = int(todo.pop()[1:])
        if j in w.v: new = (w.x[j][2] | F(o for i, o in w.orig if i == j)) - out - me; out = out | new; todo |= {x for x in new if x[1:].isdigit()}
    return out
def originals(w, d, all_):
    """The numbers of the start itself: those it is known by, else the ones with its contents that say of no other of these that they have seen it."""
    those = {i: w.v[i][2] for i in all_ if w.v[i][1] == d["base"]}
    return d["me"] or F(f"#{i}" for i, k in those.items() if not k & {f"#{j}" for j in those if j != i})
def put_in(w, n, d, all_):
    """What Steam may have put in while this device slept, so what was there then doesn't count as there before (step 8). Beside what was newest next to the start (d["near"], since step 2):
    whatever has turned up since this one's last session here began and that the start doesn't hold, whoever has uploaded it, also when it isn't the newest any more or somebody has given it
    up; and what has the same contents. Going by whose a device is ("add") asks as often, needs a field in each version, and that one is easily written wrong when a device changes hands."""
    if not NEARSTEAM: return d["near"]
    theirs = NONE.union(*[x["mine"] for m, x in w.d.items() if m != n and m in w.steam], [f"#{i}" for i in all_ if len(w.x[i]) > 6 and f"#{i}" not in d["mine"]] if NEARSTEAM != "new" else NONE)
    if NEARSTEAM == "said": theirs = theirs - w.ludo
    if NEARSTEAM in ("all", "onlyall"): theirs = F(f"#{i}" for i in all_ if f"#{i}" not in d["mine"])      # whoever's: nobody has to know whose a device is, or was
    held = d["past"].union(d["start"], d["me"]); has = {w.v[i][1] for i in all_ if f"#{i}" in d["start"] or f"#{i}" in d["me"]}
    news = F(f"#{i}" for i in all_ if f"#{i}" in theirs - held and w.v[i][1] != d["base"] and (COPIES == "1" or w.v[i][1] not in has or COPIES in ("place", "seen", "said") and in_its_place(w, i, d["base"], all_, d["me"].union(same_as(w, d["me"]), (x_ for x_, m_ in d["was_at"] if m_ == d["base"])), d["past"].union(d["mine"])))); like = {w.v[int(x[1:])][1] for x in news}
    return news | F(f"#{i}" for i in all_ if w.v[i][1] in like and f"#{i}" not in d["start"]) | (NONE if NEARSTEAM in ("only", "onlyall") else d["near"])
def in_its_place(w, i, marks, all_, me=NONE, past=None, COPIES=COPIES):
    """Whether version i has other contents and says that it has seen some with these: somebody has put it in their place, or has played on from them."""
    if COPIES == "said" and past is not None and w.v[i][1] != marks and (len(w.x[i]) > 6 or not any(x[0] == "#" and x != f"#{i}" for x in w.v[i][2])): return True      # a 1.1.1 can't say how its saves came about, and this one says nothing of what it goes on from: perhaps they have been put in the place of the start
    if COPIES in ("seen", "said") and RULES != "vanished" and past is not None and w.v[i][1] != marks and any(x[0] == "#" and x[1:].isdigit() and int(x[1:]) not in all_ and x not in past and x not in me for x in w.v[i][2]): return True      # it says that it has seen one that isn't there any more and wasn't there before this device's last session either: nobody can say what that one held
    has_seen = seen_by(w, i, w.v[i][2]); return w.v[i][1] != marks and (bool(has_seen & me) or any(f"#{j}" in has_seen and w.v[j][1] == marks for j in all_))
def seen_all(w, d, lines):
    d["there"] = d["there"] | {f"#{i}" for i, x in w.v.items() if x[0].lstrip("~") in lines}
    if d["bin"]: d["there"] = d["there"] | {f"#{i}" for i, l, c, _ in w.bin if l in lines}; d["bin"] = False

def take(w, n, hs, all_, lines, told=None):
    """hs: the newest, all with the same contents. What they say counts together. told: the same for the judge only, where 1.1.1 takes the last of several with the same contents because another one of them goes on from what is here."""
    d = w.d[n]; c = w.v[hs[0]][1]; own, gone = (NONE.union(*[w.v[h][j] for h in told or hs]) for j in (3, 4)); gone = gone - own; k = NONE.union(*[all_[h][1] for h in hs])
    waits = real(w, n) and len(joined(d["line"], w.files)) > 1 and not one(w, w.heads(joined(d["line"], w.files)))      # rule 8 of lines.md: see WAITING111
    mine_ = d["own"] - passed_over(w, d) - only_there(w, d)
    if undoes(w, c, own, gone, mine_, NONE.union(*[x for i, x in w.claims if f"#{i}" in k])) and not undoes(w, c, own, gone, mine_, traceless(w, d, lines or F([d["line"]]), k).union(*[x for i, x in w.claims if f"#{i}" in k])): gone = gone | d["own"] - own; w.excused = w.excused | d["own"]; mine_ = NONE
    if undoes(w, c, own, gone, mine_, NONE.union(*[x for i, x in w.claims if f"#{i}" in k])):
        between_old = real(w, n) and any(x[1] == d["marks"] and any(x[2] <= h for h in w.past111) for x in w.v.values())      # both are on 1.1.1: one on a device of Steam's has gone over it without asking, and the other goes by the numbers. As it is today (3.4)
        if not waits and not between_old: raise Bad(f"{n}: what was given up comes back without asking")
        WAITING111[0] += waits; w.excused = w.excused | d["own"]
    if d["unsent"] and not d["marks"] <= c: raise Bad(f"{n}: saves that were never uploaded from here replaced without asking: {sorted(d['marks'] - c)}")
    d["unsent"] = False
    if d["marks"] <= c: settle(w, went_off(d["own"]) - own)
    elif real(w, n) and any(x[1] == d["marks"] and hidden(w, x[2], x[3]) for x in w.v.values()): gone = gone | d["own"] - own; w.excused = w.excused | gone      # a 1.1.1 goes by the numbers alone: it can't read that the newest doesn't name the one it is at, nor the one that has gone on from it (9.1, no. 21)
    elif not wished(mine_) <= told_of(w, c, own, gone) and not waits: raise Bad(f"{n}: saves replaced without asking: {sorted(d['marks'] - c)}")
    if d["marks"] != c and RULES != "keepspast": d["past"] = NONE          # our own program has put other saves in hand: these don't go on from its last session
    d["mid"] = None; d["own"] = own; d["gone"] = (d["gone"] | gone) - d["own"]; d["marks"] = d["came"] = c; d["lev"] = k; d["knows"] = names(d["knows"]) | k; level(w, d, lines)

def passed_over(w, d):
    """For the judge: what users have decided elsewhere for the very contents that are here, and a 1.1.1 on a device of Steam's has gone over since. This device isn't at one of those versions, it only has the same contents: it has decided nothing and loses nothing, and
    goes on with the others (step 2's third example in the text). Or it was decided on that very 1.1.1, and what Steam has put in there since says that it goes on from that (3.4)."""
    at_ = d["pos"][0] if d["pos"] else NONE
    over_ = w.past111 | (w.hid if HIDTOO else NONE)      # or it is covered by the numbers since a 1.1.1 went on counting under its first name (9.1, no. 21): nobody else may cover what a user has decided
    return F(t for t in d["own"] if t[:5] in ("kept-", "took-") and all(any(v[2] <= h for h in over_) and (f"#{i}" not in at_ or t[5] in w.old and t[5] in w.steam) for i, v in w.v.items() if t in v[3])) if over_ else NONE
def traceless(w, d, lines, k=None):
    """For the judge: what a 1.1.1 had laid beside the history without a number, and it isn't there any more: cleared, or a user has deleted it before this device saw it. No version tells of it, so nobody can know that it was given up (9.1, nos. 2 and 3)."""
    if not TRACELESS2: return NONE
    lost = NONE.union(*[c for i, c in w.wiped if not WIPEDALL or f"#{i}" not in d["there"]], *[c for i, l, c, mute in w.bin if not THROWNBAD and mute and l in lines and f"#{i}" not in d["there"]])
    return lost - NONE.union(*[v[1] for i, v in w.v.items() if v[0].lstrip("~") in lines and (not TRACEH or k is None or v[0][0] == "~" or f"#{i}" in k)]) if lost else NONE
def only_there(w, d):
    """For the judge: what a user has decided on another device, and that came here along with the saves (Steam, or a hand): no version tells of it yet, so no program here can know. Once it is uploaded, those who are asked are told."""
    return F(t for t in d["own"] if t[:5] in ("kept-", "took-") and "!" + t[5:] not in d["knows"] and "!" + t[5:] + "~" not in d["knows"] and not any("!" + t[5:] in v[2] or "!" + t[5:] + "~" in v[2] or t in v[3] for v in w.v.values())) if ONLYTHERE else NONE
def hidden(w, k, own):
    """For the judge: these are covered by the numbers of a later one that doesn't name them (in between two losses, or gone on from there), or are all in one that is: the later one of a game that nobody watched names nothing of the earlier."""
    return any(k <= h for h in w.hid | w.past111) or any(v[2] in w.hid | w.past111 and wished(own) <= v[3] for v in w.v.values())
def went_off(tags): return F(t for t in tags if t[:4] == "kept" and t[4] != "-")
def settle(w, tags):
    """What somebody kept by going off is in the saves they go on with now: nobody needs to be told of it any more."""
    if not tags: return
    w.v = {i: (l, c, k, own - tags, gone - tags) for i, (l, c, k, own, gone) in w.v.items()}; w.gave = F((x, g - tags) for x, g in w.gave)
    less = lambda s: (s[0], s[1], s[2] - tags, s[3] - tags) if s[0] != "N" else ("N", tuple((k, x - tags if k in ("own", "gone") else x) for k, x in s[1]))
    def over(d):
        d["own"] = d["own"] - tags; d["gone"] = d["gone"] - tags; d["left"] = tuple(map(less, d["left"]))
        if d["at"] and len(d["at"]) > 3: d["at"] = d["at"][:3] + (tuple(map(less, d["at"][3])),)
    for d in w.d.values():
        x = dict(d["was"][1], was=None) if d["was"] and d["was"][0] == state_of(d) else None; over(d)
        if x: over(x); d["was"] = (state_of(d), state_of(x), d["was"][2])      # no program has looked at the saves for that: what nobody has seen stays that

def woken(w, n, all_):
    """Steam had put these in while the device slept: the start is that version from then on. First of all, for what was played since may be in the cloud already, brought to
    another device by Steam; and what waited goes up with what is known by then."""
    d = w.d[n]
    if d["woke"] and RULES != "nolook" and any(c == d["woke"] for c, k in all_.values()):
        d["base"] = d["woke"]; d["me"] = d["start"] = NONE; d["slept"] = False; d["woke"] = None; d["knows"] = F(x for x in d["knows"] if x[0] not in "#!") | {"?"}
def aware(w, n, lines):
    """The saves here under all the names they have in these lines."""
    d = w.d[n]
    for i, (l, c, k, own, gone) in w.v.items():                     # for the book: the very same saves are the same save, whoever chose them. 1.1.1 doesn't read what lies beside the history
        if (l if real(w, n) else l.lstrip("~")) in lines and c == d["marks"]: d["own"] = d["own"] | own; d["gone"] = (d["gone"] | gone) - d["own"]
    if n not in w.old:
        all_ = {**w.known(lines), **w.beside(lines)}                    # also those kept beside the history: they are under their name in the same folder
        if RULES != "asks" and any(w.v[h][1] == d["marks"] for h in w.heads(lines)):   # the same as the newest: that it went off, and nobody has heard of it, is over
            d["knows"] = F(x for x in d["knows"] if x[:4] != "!off" or any(x in v[2] for v in w.v.values())); settle(w, went_off(d["own"]))
        moved = d["woke"]
        if RULES != "asleep": woken(w, n, all_)
        moved = moved and not d["woke"]
        here = [k for c, k in all_.values() if c == d["marks"]] if RULES != "asks" else []
        for i in [i for i, (c, k) in all_.items() if c == d["marks"] and any(j == i for j, _ in w.false)] if here else ():      # for the judge: that one looks as if it had been played over there, and was copied in while the game was open. Whoever has the very same saves says what that one says
            ex = NONE.union(*[w.v[int(x[1:])][3] | w.v[int(x[1:])][4] for x in w.v[i][2] if x[1:].isdigit() and int(x[1:]) in w.v]) - d["own"]; d["gone"] = d["gone"] | ex; w.excused = w.excused | ex; UNSEEN[0] += 1
        if here and n in w.steam and STEAMREC == "newest" and not d.get("own_up") and not (d["me"] and d["base"] == d["marks"] and "?" not in d["knows"]) and not any(w.v[h][1] == d["marks"] for h in w.heads(lines)): return
        if here and (d["again"] and d["chain"] or PUTBACK and not d["chain"] and d["sawit"] != d["marks"] and FEW and is_past(w, n, d["marks"], True)) and n not in w.steam and not any(w.v[h][1] == d["marks"] for h in w.heads(lines)):
            if not (d["again"] and d["chain"]): really(w, n, d["marks"])
            on = played_on(w, d, all_, n)
            if on: d["knows"] = (d["knows"] - {"?"}).union(*on); d["start"] = d["start"].union(*on); d["me"] = d["me"] | {f"#{i}" for i, (c, k) in all_.items() if c == d["base"] and of_these(w, i, k, on)}
            d["before"] = NONE.union(*[seen_before(w, i) for i, (c, k) in all_.items() if c == d["marks"]]); d["back"] = "up"; AGAIN[0] += 1; return
        if here and not d["chain"] and n not in w.steam and not any(w.v[h][1] == d["marks"] for h in w.heads(lines)):
            if UP and d["came"] != d["marks"] and d["stood"]: d["back"] = "up"; return          # older saves that somebody has put here: they go up as played on from where the device was, and its user isn't asked
            d["back"] = RULES != "behind"; PUT[0] += 1; d["last"] = d["stood"] if d["back"] and LAST else NONE
        if here:
            had = NONE if not d["chain"] else names(d["knows"]) | d["mine"] if d["before"] is None else d["before"]
            by_itself = PLAIN and RULES != "silent" and (not d["chain"] or "?" in d["knows"]) and d["stood"] and (not any(d["stood"] <= k for k in here) or d["lost"])
            d["knows"] = (names(d["knows"]) if d["chain"] or RULES == "adds" else NONE).union(*here)
            if by_itself or d["lost"] and UPLOST and PLAIN and RULES != "silent": d["knows"] = d["knows"] | {f"#{n}.{max(w.v)}"}       # somebody may have given up here what no program has seen, or what one has seen and never uploaded: a number is used up for it, also when what took its place is in the cloud already
            only = STEAMREC == "also" and n in w.steam and not d.get("own_up") and not (d["me"] and d["base"] == d["marks"] and "?" not in d["knows"] and not d["only"]) and not any(w.v[h][1] == d["marks"] for h in w.heads(lines))
            level(w, d, lines, had=had); d["only"] = only; d["came"] = d["marks"]                 # taken for that version: the next one made of these saves names it as the one it goes on from
        else:
            on = played_on(w, d, all_, n); by = d["me"]
            if on and not d["chain"] and FEW:
                for c in let_through(w, n, d): really(w, n, c)
            if on and not d["chain"] and any(c == d["base"] and of_these(w, i, k, on) and f"#{i}" not in by | d["mine"] and {t for t in w.v[i][3] if t[:5] in ("took-", "kept-") and t[5:6] != n} - d["own"] - d["gone"] for i, (c, k) in all_.items()) and apart_from_us(w, n, d) and not let_through(w, n, d):      # over what a user has chosen on another device
                APART[0] += 1
                if STRICT: bad(f"{n}: saves of somebody who keeps to himself, brought over by hand, go up as played on from what was chosen")
            if on: d["knows"] = (d["knows"] - {"?"}).union(*on); d["start"] = d["start"].union(*on); found = [i for i, (c, k) in all_.items() if c == d["base"] and of_these(w, i, k, on)]; d["me"] = d["me"] | {f"#{i}" for i in found}
            for i in found if on and FALSEPLAY else ():
                if any(j == i for j, _ in w.false):
                    d["gone"] = (d["gone"] | w.v[i][3] | w.v[i][4]) - d["own"]; w.excused = w.excused | w.v[i][3] | w.v[i][4]; UNSEEN[0] += 1
                    ex = NONE.union(*[lost for t_, _, lost in w.kept if t_ in w.v[i][3]]) & d["marks"]      # and what a user has given up by going back to that one: by what it says it had been there before, so nobody can know that either
                    if ex: w.claims = w.claims | {(i, ex)}
            if on: d["gone"] = d["gone"].union(*[w.v[i][4] & w.excused for i in found]) - d["own"]      # for the book: whoever goes on from that one takes along what nobody could know there (nobody_knows)
            if on and not d["chain"]: d["gone"] = d["gone"].union(*[told_of(w, w.v[i][1], w.v[i][3], w.v[i][4], OWNBOOK) if d["swap"] else w.v[i][4] for i in found if w.x[i][2] & by]) - d["own"]      # for the book: what was given up for that one is given up here, too, also when the saves were gone since and somebody began anew. Only when it says that it is the very one these were played on from, whatever the rules think
            if on and moved: told_there(w, d, on, all_)
            if RULES == "moves": seen_all(w, d, lines)

def original(w, i, lines):
    """The only newest, and nothing else in these lines has the same contents."""
    return tuple(w.heads(lines)) == (i,) and sum(x[1] == w.v[i][1] and x[0].lstrip("~") in lines for x in w.v.values()) == 1
def choose(w, n, shown, pick, lines, back=False, clear=False):
    """The user has seen all these and picks one: the rest is given up, and a new version says so. Only with the rule `clear` none is made where it can be
    said from what the saves given up here were played on, and the one that is picked is the only newest and no copy; that is what this returns."""
    if RULES != "asides" and not real(w, n): dozed(w, n, lines)
    aware(w, n, lines); d = w.d[n]
    if not real(w, n): w.chose = w.chose | {(n, -1)}
    stays = clear and n not in w.old and n not in w.steam and pick != "mine" and not back and d["chain"] and bool(d["me"]) and "?" not in d["knows"] and original(w, shown[pick % len(shown)], lines)
    if pick != "mine" and not back: settle(w, F(t for t in d["own"] if t.startswith(f"kept-{n}")))        # for the judge: what was wished for here before is over
    if d["before"] is None or RULES == "anew": d["before"] = names(d["knows"]) | d["mine"]    # all that comes now comes by what the user decides
    if d["lost"] and UPLOST and USEDUP and not real(w, n): d["knows"] = d["knows"] | {f"#{n}.{max(w.v)}"}; d["lost"] = False; d["left"] = ()      # what a program has seen here, was never uploaded and is gone: a number is used up for it, whatever comes next
    if pick != "mine" and real(w, n): mute_copy(w, n)
    elif pick != "mine" and RULES != "unnamed" and not any(v[1] == d["marks"] and f"#{i}" in d["knows"] for i, v in w.v.items()):    # kept beside the history, and named: nobody takes it or is asked about it
        used = F(x for x in d["knows"] if x.startswith(f"#{n}.") and not any(x in v[2] for v in w.v.values())) if ASIDEUSED else NONE
        i = max(w.v) + 1
        if d["chain"] and d["mid"] and not any(v[1] == d["mid"][0] for v in w.v.values()): w.false = w.false | {(i, d["marks"])}      # for the judge: copied in while the game was open, and no program had ever uploaded these: this copy says that they were played here
        ex = nobody_told(w, d, lines) if d["slept"] and d["chain"] else NONE; ex = ex.union(*[w.v[int(x[1:])][3] | w.v[int(x[1:])][4] for x in d["me"] if ex and int(x[1:]) in w.v and w.v[int(x[1:])][1] - d["marks"] <= ex]) - d["own"]; w.excused = w.excused | ex      # for the judge, as in put(): a new game that Steam brought while the device slept, and this copy says that it goes on from what was here before. Whoever is found to have the very same saves says so, too
        w.v[i] = ("~" + d["line"], d["marks"], (names(d["knows"]) if d["chain"] or RULES == "claims" else used) | {f"#{i}"}, d["own"], d["gone"] | ex - d["own"]); d["knows"] = names(d["knows"]) | {f"#{i}"}; sign(w, n, i)
    more = w.known(lines); all_ = [w.v[i][:2] + (more[i][1] if i in more else w.v[i][2],) + w.v[i][3:] for i in shown]; own = d["own"] if pick == "mine" else all_[pick % len(shown)][3]
    all_marks = d["marks"].union(*[v[1] for v in all_])
    seen_ = d["own"].union(d["gone"], *[v[3] | v[4] for v in all_]) - own       # for the book: what this user has seen given up. Not what another one did with the same saves and hasn't told anybody yet
    d["gone"] = told_of(w, d["marks"], d["own"], d["gone"], OWNBOOK).union(*[told_of(w, v[1], v[3], v[4], OWNBOOK) for v in all_]) - own; d["own"] = own
    d["knows"] = (d["knows"] if pick == "mine" else names(d["knows"])).union(*[v[2] for v in all_]) | (NONE if stays else {f"!{n}{max(w.v) + 1}.{len(w.went)}" + "~" * real(w, n)})
    if pick != "mine" and RULES != "keepspast": d["past"] = NONE
    if pick != "mine": d["last"] = NONE; d["mid"] = None; d["marks"] = d["came"] = all_[pick % len(shown)][1]; d["lev"] = d["knows"]; level(w, d, lines); i = shown[pick % len(shown)]; d["same"] = w.x[i][2] | {f"#{i}"} if RULES != "number" and (not back or RULES == "older") else NONE
    elif d["marks"] == d["base"] and d["me"] and RULES == "older": d["same"] = d["me"]
    if not real(w, n): d["orig"] = (f"#{shown[pick % len(shown)]}", tuple(sorted(d["marks"]))) if back and pick != "mine" else ()
    if pick != "mine" and RULES == "anew": d["before"] = NONE.union(*[v[2] for v in w.v.values() if v[1] == d["marks"]])
    d["back"] = d["unsent"] = False; w.gave = w.gave | {(d["marks"], d["gone"])}; t = f"{'kept' if pick == 'mine' or back else 'took'}-{n}{max(w.v) + 1}.{len(w.went)}"; d["own"] = d["own"] | {t}; w.kept = w.kept | {(t, d["marks"], (all_marks | wished(seen_)) - d["marks"] - F(x for x, c_, _ in w.kept if c_ == d["marks"]))}      # who has gone back to the same saves as somebody before hasn't decided against that
    return stays

def one(w, hs): return len({w.v[h][1] for h in hs}) == 1            # several with the same contents count as one
def pending(w, d):
    """What was done here and no version tells of yet: a choice of the user's, or that it was turned off (what is here has counted as something of its own since)."""
    said = NONE.union(*[v[2] for v in w.v.values()]); return F(x for x in d["knows"] - said if x[0] == "!" and (RULES != "stays" or x[:4] != "!off"))
def stands(w, d, lines):
    """Which version these saves are: the newest when that has the same contents, else the one it was until now, else the newest of those with the same contents."""
    hs = [i for i in w.heads(lines) if w.v[i][1] == d["marks"]]
    if hs: d["pos"] = (F(f"#{i}" for i in hs), d["marks"]); d["unsent"] = False; return      # for the judge: what is here is the newest now, by its number; nothing of its own is left that nobody has
    if d["pos"] and d["pos"][1] == d["marks"]: return
    same = {f"#{i}": x[2] for i, x in w.v.items() if x[1] == d["marks"] and f"#{i}" in d["knows"]}
    d["pos"] = (F(i for i in same if not any(j != i and i in k for j, k in same.items())), d["marks"])
def inside(w, d, h, all_):
    """Does that version say that it knows all that is here, and all that is known here?"""
    assert d["knows"]
    if RULES != "eachname" and d["chain"] and d["marks"] == d["base"] and "?" not in d["knows"] and d["pos"] and d["pos"][1] == d["marks"] and d["pos"][0]:
        return d["pos"][0] | pending(w, d) <= all_[h][1]            # nothing new here, and it is known which version this is: that one is enough. Others with the same contents are for those who are at them
    return d["knows"] <= all_[h][1] or d["marks"] == w.v[h][1] or RULES == "reads" and goes_on(w.v[h][1], d["marks"], d["knows"], all_)

def news(w, n, lines):
    """The newest that aren't known here."""
    all_ = w.known(lines); return [h for h in w.heads(lines) if not all_[h][1] <= w.d[n]["knows"]]
def listed(w, new):
    """What the question shows beside the saves here. ONEBY: the window has room for one only (until step 13), the others are asked about after that."""
    return tuple(new[-1:]) if ONEBY and not one(w, new) else tuple(new)
def plain(w, n, new, lines):
    """There is nothing to ask: one newest version, and it says that it knows all that is here."""
    all_ = w.known(lines)
    if RULES != "eachname" and not one(w, w.heads(lines)): return False
    return one(w, new) and (any(inside(w, w.d[n], h, all_) for h in new) or w.d[n]["knows"] <= NONE.union(*[all_[h][1] for h in new]))

def to_send(w, d, lines):
    """Saves that are in no version of these lines, or a choice of the user's that no version tells of yet. That the same saves have got one
    more name is no reason to upload them again."""
    if chose(w, d): return True
    if RULES != "quiet" and w.known(lines) and not one(w, w.heads(lines)) and all(w.known(lines)[h][1] <= d["knows"] for h in w.heads(lines)): return True
    return not any(c == d["marks"] and (RULES != "again" or d["knows"] <= k) for c, k in w.known(lines).values())
def tell(w, n):
    d = w.d[n]; new = (d["line"], d["offs"])
    if w.recs[n] != new: w.recs[n] = new; return True

def read_devices(w, n):
    """What the others' files say of who is where. At every sync that would be too much: once a day, and when a switch is turned."""
    d = w.d[n]; d["view"] = tuple(w.recs[m][0] for m in NAMES); d["saw"] = d["saw"].union(*[r[1] for r in w.recs.values()]); d["over"] = d["over"] - set(d["view"])
def read_folders(w, n, *begin):
    """Lists the folders from here on. A file that is there in one of two lines only is put into the other one, too."""
    d = w.d[n]; got = F().union(*[joined(l, w.files) for l in (d["line"], *begin)])
    d["saw"] = d["saw"] | {i for i, a, b in w.files if a in got}
    lacks = F((i, b, a) for i, a, b in w.files if a in got and (b, a) not in {(x, y) for _, x, y in w.files})
    if lacks and RULES != "half": w.files = w.files | lacks; counts(w); d["saw"] = d["saw"] | {i for i, *_ in lacks}; return True

def begun(w, n):
    """A switch that was turned on and not finished: this device noted that for itself."""
    d = w.d[n]; d["doing"] = None
    if d["todo"]:
        if RULES != "late": tell(w, n)
        i, m, a, b, saw = d["todo"]
        for x, y in ((b, a), (a, b)) if RULES != "first" else ((a, b), (b, a)):
            if (x, y) not in {(p, q) for _, p, q in w.files}: link(w, n, i, m, x, y, saw); yield "has put the file there that was still to come"
        d["todo"] = None

def link(w, n, i, m, x, y, saw):
    w.files = w.files | {(i, x, y)}; w.asked[i] = (n, m, saw); counts(w)
    if any(j == i for j, *_ in w.done): w.d[n]["saw"] = w.d[n]["saw"] | {i}
def counts(w):
    """The switch counts as turned from when both files are there. Interrupted before that, those who go on may find it on or off."""
    pairs = {(a, b) for _, a, b in w.files}; have = {j for j, *_ in w.done}
    for i, a, b in sorted(w.files):
        if i in w.asked and i not in have and (b, a) in pairs: w.done = tuple(sorted(w.done + ((i, *w.asked[i]),))); have.add(i)
def number(w): return 1 + max([j for j, *_ in w.done] + [x["todo"][0] for x in w.d.values() if x["todo"]] + [r[1] for x in w.d.values() for r in x["doing"] or () if r[0] == "file"] + [j for j, *_ in w.files] + [0])

def sync(w, n):
    d = w.d[n]; d["asked"] = None; d["want"] = None
    if n not in w.old:
        yield from begun(w, n)
        if read_folders(w, n): yield "puts the second file there"
    yield from on_lines(w, n)
    if n not in w.old and tell(w, n): yield "has written its own file"

def laid_since(w, d, u):
    """What has been laid beside since this device last stood level, and no version in the history says that it has seen: somebody has given it up in the meantime. The start itself, or something that Steam may have put in while this one slept."""
    told_ = NONE.union(*[v[2] for v in w.v.values() if v[0] in u]); old = d["past"].union(d["me"], *[seen_before(w, int(x[1:])) for x in d["me"] if x[1:].isdigit() and int(x[1:]) in w.v]); like = {v[1] for i, v in w.v.items() if f"#{i}" in old} - {d["base"]}
    return [i for i, v in w.v.items() if v[0][0] == "~" and v[0][1:] in u and f"#{i}" not in told_ | d["there"] | d["mine"] and (v[1] == d["base"] if ASIDELATE == "same" else v[1] not in like)]
def dozed(w, n, u):
    """A session on a device of Steam's that slept, played on from what a user had chosen: Steam may have put in what was given up for that. Then it says nothing of where it comes from, whether it goes up or
    is only laid aside because the user goes back to something else. Whose the device was while it was played counts, not whose it is when this goes up."""
    d = w.d[n]
    # What was seen on waking helps when it is what was there before the device slept, or something that the cloud has.
    seen = RULES != "nolook" and d["woke"] and (RULES == "looked" or d["woke"] == d["base"] or any(c == d["woke"] for c, k in {**w.known(u), **w.beside(u)}.values()))
    if SCAR and (n in w.steam or RULES != "whosenow") and d["slept"] and not seen and d["marks"] != d["base"] and (d["scar"] or lies_beside(w, d, u) or ASIDELATE and RULES != "asidelate" and laid_since(w, d, u)):      # Steam may have put in what was given up for the start, or what lies beside it
        if (not d["scar"] or SCARBEFORE) and PARALLEL != "short" and d["before"] is None:      # what is certain all the same: the start, and what had been seen before it, was there before this session began. Without that the next devices go on being asked for nothing
            me_ = originals(w, d, {**w.known(u), **w.beside(u)}); d["before"] = me_.union(*[original_before(w, int(x[1:]), True) for x in me_ if x[1:].isdigit() and int(x[1:]) in w.v])
        d["base"] = d["me"] = d["start"] = NONE; d["slept"] = False; d["chain"] = False; d["scar"] = NONE; d["knows"] = F(x for x in d["knows"] if x[0] not in "#!") | {"?"}
def on_lines(w, n):
    if real(w, n): yield from by_111(w, n); return
    d = w.d[n]; u = reads(w, n)
    dozed(w, n, u)
    if n in DUP and n not in w.old and what_waited(w, n, u): d["own_up"] = True; yield "uploaded what waited"
    aware(w, n, u); d.pop("own_up", None)
    if CUT: yield "read what is there"
    if d["back"] == "up":
        if any(d["stood"] <= k for c, k in w.known(u).values()): put(w, n, d["line"], u); yield "uploaded"
        else: d["back"] = True
    if to_send(w, d, u) and not any(d["knows"] <= k for c, k in w.known(u).values()): put(w, n, d["line"], u); yield "uploaded"
    if n not in w.steam:
        new = news(w, n, u)
        if d["back"]: d["asked"] = tuple(w.heads(u))                 # these are an older version that somebody has put here: that one, or the newest?
        elif plain(w, n, new, u): take(w, n, new, w.known(u), u); yield "taken"
        elif new: d["asked"] = listed(w, new)
        if RULES in ("unread", "daily") and not d["asked"]:
            d["over"] = d["over"] | {l for l in u if l != d["line"] and l not in d["view"] and all(k <= d["knows"] for c, k in w.on([l]).values())}
    if not d["asked"] and d["base"] == d["marks"]: d["came"] = d["marks"]
    if n not in w.old: yield from hand_on(w, n)

def lacking(w, n):
    """The lines that somebody reads who can't read the others, and that lack the newest. And every line on which nothing tells of what a user has chosen, whoever reads
    it: one of its devices may be put back on 1.1.1, the others hear of that hours later, and until then it would take what that user didn't want."""
    d = w.d[n]; u = reads(w, n); hs = w.heads(u); out = []
    if RULES == "alone" or not one(w, hs): return out
    c = w.v[hs[0]][1]; own, gone = (NONE.union(*[w.v[h][j] for h in hs]) for j in (3, 4)); gone = gone - own; all_ = w.known(u); k = NONE.union(*[all_[h][1] for h in hs])
    late = {d["view"][NX[m]] for m in w.old}; chosen = F(x for x in k if x[0] == "!" and x[:4] != "!off" and x[-1] != "~") if RULES != "waiting" and len(u) > 1 else NONE     # that 1.1.1 made one by somebody's choice can't be seen from it
    for l in sorted(u if chosen else late & u):
        there = w.on([l]).values()
        if l not in late and chosen <= NONE.union(*[k2 for c2, k2 in there]): continue
        if any(c2 == c and (RULES == "bare" or k <= k2) for c2, k2 in there): continue
        if RULES == "rash" or all(k2 <= k for c2, k2 in there): out.append(((l, c, k, own, gone), (NONE.union(*[seen_before(w, h) for h in hs]), NONE, NONE, True, F(f"#{h}" for h in (w.heads([l]) if WAY == "parent" else hs)) if WAY != "stop" else NONE)))
    return out
def hand_on(w, n):
    for new, says in lacking(w, n): i = max(w.v) + 1; w.v[i] = new; w.x[i] = says; w.chose = w.chose | {(n, -1)}; counted(w, n, i); yield "has put a copy on the line of one that reads only that"

def turn_on(w, n, m):
    """The user turns the switch of this copy on, for the copy `m` as the page shows it: both sides are read as one, and judged as
    at any sync. Nothing is written before all is settled."""
    d = w.d[n]; d["asked"] = None; d["want"] = None; read_devices(w, n)
    yield from begun(w, n)
    if read_folders(w, n, d["view"][NX[m]]): yield "puts the second file there"
    there = joined(d["view"][NX[m]], w.files); mine = lines_of(w, n)
    if there == mine: return
    t = w.copy()                                                    # only a look: as long as nobody has chosen and no file is there, nothing has happened
    if RULES not in ("unaware", "alike") and n in DUP: what_waited(t, n, there | mine)      # what was played here and never uploaded is a version of its own, also when somebody else has the same contents (2.3)
    if RULES != "unaware": aware(t, n, there | mine)
    new = news(t, n, there | mine)
    if t.d[n]["back"]: new = list(t.heads(there | mine))
    if new and (t.d[n]["back"] or not plain(t, n, new, there | mine)): d["want"] = (m, tuple(sorted(there | mine))); d["asked"] = tuple(new) if t.d[n]["back"] else listed(w, new); return
    yield from join(w, n, m, None)

def join(w, n, m, pick):
    """Everything is decided. The device's own note, the two files, then the saves. It may be slow: what is left waits in `doing`."""
    d = w.d[n]; i = number(w); a, b = d["line"], d["view"][NX[m]]; saw = tuple(sorted(d["saw"]))
    shown = d["asked"]; d["want"] = None; d["asked"] = None
    todo = [("file", i, m, b, a, saw), ("file", i, m, a, b, saw), ("saves", shown, pick)]
    if RULES == "first": todo[0], todo[1] = todo[1], todo[0]
    if RULES == "early": todo = todo[2:] + todo[:2]
    if RULES != "unnoted": d["todo"] = (i, m, a, b, saw)
    d["doing"] = tuple(todo); yield "has noted it for itself"
    if RULES != "late" and tell(w, n): yield "has written its own file"
    while d["doing"]: yield go_on(w, n)
    if tell(w, n): yield "has written its own file"

def go_on(w, n):
    d = w.d[n]; (what, *x), *rest = d["doing"]; d["doing"] = tuple(rest) or None
    if what == "file":
        if RULES != "late": tell(w, n)
        i, m, a, b, saw = x; link(w, n, i, m, a, b, saw)
        if not any(r[0] == "file" for r in rest): d["todo"] = None
        return "has put a file into a line's folder"
    shown, pick = x; m = d["todo"][3] if d["todo"] else None
    both = lines_of(w, n) | (joined(m, w.files) if m else NONE)
    if pick is None:
        if RULES not in ("unaware", "alike") and n in DUP: what_waited(w, n, both)
        if RULES != "unaware": aware(w, n, both)
        new = news(w, n, both)
        if d["back"]: d["asked"] = tuple(w.heads(both)); return "has to ask after all"
        if plain(w, n, new, both): take(w, n, new, w.known(both), both)
        elif new: d["asked"] = listed(w, new); return "has to ask after all"
    else: choose(w, n, shown, pick, both)
    if pick is not None or to_send(w, d, both): put(w, n, d["line"], both, asked=pick is not None)
    for _ in hand_on(w, n): pass
    return "uploaded the saves for both"

def turn_off(w, n):
    """Needs no cloud. The copy is alone from here on."""
    d = w.d[n]; i = number(w); w.done += ((i, n, None, tuple(sorted(d["saw"]))),); d["saw"] = d["saw"] | {i}
    d["offs"] = d["offs"] | {i}; d["asked"] = None; d["want"] = None; d["todo"] = None; d["doing"] = None
    d["line"] = START[n] if RULES == "back" else f"own{i}{n}"; d["own"] = F(t for t in d["own"] if t[:5] not in ("kept-", "took-")) | {f"kept{i}"}; w.kept = w.kept | {(f"kept{i}", d["marks"], NONE)}
    if RULES == "seen": d["knows"] = d["knows"] | {f"!off{i}"}       # as it was before 24 December, noon: whom it had seen stays written
    elif RULES != "same": d["knows"] = d["lev"] = F([f"!off{i}"]); d["base"] = d["me"] = d["start"] = NONE; d["chain"] = True; d["back"] = False; d["pos"] = None     # only itself; the saves are looked at then
    d["before"] = None; d["run"] = NONE; d["slept"] = False; d["woke"] = None; d["hidden"] = d["same"] = NONE
    if RULES == "blurred": d["chain"] = False

def look(w, n):
    """Once a day: the devices' files are read anyway."""
    d = w.d[n]; was = d["view"], d["over"]; read_devices(w, n)
    if RULES == "daily": d["over"] = NONE; return was[0] != d["view"]
    return was != (d["view"], d["over"])

def answer(w, n, pick):
    d = w.d[n]; shown = d["asked"]
    if d["want"]:
        m, before = d["want"]; b = d["view"][NX[m]]; read_devices(w, n)
        yield from begun(w, n)
        if read_folders(w, n, d["view"][NX[m]]): yield "puts the second file there"
        there = joined(d["view"][NX[m]], w.files); mine = lines_of(w, n)
        if d["view"][NX[m]] != b or tuple(sorted(there | mine)) != before or any(i not in w.heads(there | mine) for i in shown): d["asked"] = None; d["want"] = None; return    # not as it was shown: turn it again
        yield from join(w, n, m, pick); return
    d["asked"] = None; u = reads(w, n)
    if any(i not in w.heads(u) for i in shown): return
    if real(w, n) and set(w.heads(u)) != set(shown): return         # something newer has come: it asks again
    if real(w, n) and pick != "mine" and one(w, w.heads(u)): only_here(w, n, shown[pick % len(shown)]); yield "taken"; return
    if choose(w, n, shown, pick, u, clear=RULES == "clear"):
        yield "taken as it is"; yield from hand_on(w, n); return
    if CUT and not real(w, n): yield "noted the choice"
    put(w, n, d["line"], u, asked=True, origin=shown[pick % len(shown)] if pick != "mine" else None, parent=shown[pick % len(shown)] if PARENT111 and real(w, n) and pick != "mine" else None); yield "uploaded what was chosen"      # a 1.1.1 writes that it goes on from the one that was picked (settle_on)
    if n not in w.old: yield from hand_on(w, n)

def parts(label, links):
    up = {}
    def top(x):
        while up.get(x, x) != x: x = up[x]
        return x
    for a, b in links: up[top(a)] = top(b)
    return F(F(b for b in NAMES if top(label[b]) == top(label[a])) for a in NAMES)
@functools.lru_cache(None)
def should(done, upto=None):
    """Who is with whom, by what each had seen when it turned a switch: `on` is with whoever was on the line the other was seen on."""
    off = lambda n, among: max((i for i, n2, m, _ in done if n2 == n and m is None and i in among), default=START[n])
    all_ = {i for i, *_ in done if upto is None or i <= upto}
    return parts({n: off(n, all_) for n in NAMES}, [(off(n, {j for j in all_ if j < i}), off(m, saw)) for i, n, m, saw in done if m and i in all_])
@functools.lru_cache(None)
def orders(done):
    """Every order the switches can have been turned in, one after the other: whoever had seen another comes after it."""
    out = set(); before = {i: F(saw) | {j for j, n2, *_ in done if n2 == n and j < i} for i, n, m, saw in done}
    for p in itertools.permutations(done):
        seen = set(); g = dict(START)
        for i, n, m, _ in p:
            if not before[i] <= seen: break
            seen.add(i)
            if m is None: g[n] = i
            elif g[n] != g[m]: x, y = g[n], g[m]; g = {a: y if l == x else l for a, l in g.items()}
        else: out.add(F(F(b for b in NAMES if g[b] == g[a]) for a in NAMES))
    return out
@functools.lru_cache(None)
def ever(done, hands=()):
    """From whom saves can have come to whom: they were together at some time, or each with a third."""
    out = set(); every = {i for i, *_ in done}; off = lambda n: [START[n]] + [i for i, n2, m, _ in done if n2 == n and m is None]
    links = [(max((j for j in off(n) if j != START[n] and j < i), default=START[n]), max((j for j in off(m) if j in saw), default=START[m])) for i, n, m, saw in done if m]
    for a in NAMES:
        for b in NAMES:
            for x in off(a):
                for y in off(b):
                    todo = [x]
                    for l in todo: todo += [q if p == l else p for p, q in links if l in (p, q) and (q if p == l else p) not in todo]
                    if y in todo: out.add((a, b))
    out |= {(a, b) for a, b in hands} | {(b, a) for a, b in hands}
    for m in NAMES:
        for a in NAMES:
            for b in NAMES:
                if (a, m) in out and (m, b) in out: out.add((a, b))
    return out
MADE = {**{l: [n for n in NAMES if START[n] == l] for l in START.values()}, **({"l1": ["A", "B"], "b0": ["B"]} if WORLD == "counts" else {})}

def finish(w0, picks, left):
    try: return finish_(w0, picks, left)
    except Bad as e:
        if WAS and str(e).startswith("E:"): return []      # what a 1.1.1 on a device of Steam's does itself isn't told here (3.4, and the third group of 9.1)
        raise
def finish_(w0, picks, left):
    w = w0.copy(); order = itertools.cycle(picks)
    for d in w.d.values():
        d["doing"] = None
        if d["want"]: d["want"] = None; d["asked"] = None            # a question about a switch nobody answered: it stays off
    for turn in range(7):
        still = True
        for n in left:
            if n not in w.old and look(w, n): still = False
            if n not in w.old: LISTS[0] += len(reads(w, n)); LISTS[1] += 1
            for _ in range(2):
                quiet = True
                for x in sync(w, n): quiet = quiet and x == "read what is there"
                if w.d[n]["asked"]:
                    ASKED[0] += 1; quiet = False
                    for _ in answer(w, n, next(order)): pass
                if quiet: break
                still = False
        if still: break
    else: return ["it never comes to an end"]
    group = {n: joined(w.d[n]["line"], w.files) for n in NAMES}; cut = lambda parts: F(F(x for x in g if x in left) for g in parts) - {NONE}
    if w.done and any(n not in w.old for n in left):
        now = cut(F(F(b for b in NAMES if group[b] == group[a]) for a in NAMES))
        if now != cut(should(w.done)): return ["those who are together in the end aren't those the user has put together"]
        if len(w.done) < 6: ORDERED[0] += 1; ALONE[0] += now not in {cut(o) for o in orders(w.done)}
    for n in left:
        d = w.d[n]
        if d["asked"]: return [f"{n} is asked for ever"]
        if n in w.steam: continue
        u = lines_of(w, n); hs = w.heads(u)
        if not one(w, hs): return [f"{n} sees {len(hs)} newest versions in the end, unasked"]
        if w.v[hs[0]][1] != d["marks"]: return [f"{n} doesn't have the newest in the end"]
        if any(l in u and not c <= d["marks"] and not wished(own) <= told_of(w, d["marks"], d["own"], d["gone"]) and not hidden(w, k, own) for l, c, k, own, _ in w.v.values()): return ["progress of the group that nobody is told of"]
        if any(l in u and undoes(w, d["marks"], d["own"], d["gone"], own, NONE.union(*[x for i, x in w.claims if f"#{i}" in d["knows"]])) and not any(k <= h for h in w.past111) for l, _, k, own, _ in w.v.values()): return ["what somebody had gone back to is gone, and nobody is told"]
        if any(all((n, m) not in ever(w.done, w.hands) for m in MADE.get(x) or [x[0].upper()]) for x in d["marks"]): return [f"{n} has saves that can't have come to it"]
    for o in w.old:
        with_ = [n for n in left if n not in w.steam and n not in w.old and group[n] == group[o]] if o in left else []
        if with_: BEHIND[1] += 1; BEHIND[0] += w.d[with_[0]]["marks"] != w.d[o]["marks"]
    for a, b in itertools.combinations([n for n in left if n not in w.steam and n not in w.old], 2):
        if group[a] == group[b] and w.d[a]["marks"] != w.d[b]["marks"]: return [f"{a} and {b} are together with different saves"]
    return []

def state_of(d): return tuple((k, x) for k, x in d.items() if k not in ("was", "st", "anc", "sy"))
def unseen(d):
    """How it was here when a program last looked, and which wishes for the judge's book are over since."""
    ok = d["was"] and d["was"][0] == state_of(d); return (dict(d["was"][1], was=None), d["was"][2]) if ok else (dict(d, was=None), NONE)
def carry(d, e, change):
    """Another version of the program: what no program has looked at stays that."""
    if d["was"] and d["was"][0] == state_of(d): x = dict(d["was"][1], was=None); change(x); e["was"] = (state_of(e), state_of(x), d["was"][2])
def in_steam(t, w, d, o):
    """For the judge: those of another device don't hold what is here, and Steam brings them all the same: over there its own question has been answered. That is given up, and no program of ours hears of it."""
    if not CONFLICT or d["marks"] < o["marks"] and (not TAKES or d["st"] in o["anc"] or d["sy"][1] == d["marks"] and d["sy"][0] in o["anc"]): return NONE      # also when these are the older ones: somebody has answered over there that they are to stay
    all_ = told_of(w, d["marks"], d["own"], d["gone"]); lost = all_ - o["own"]; t.excused = t.excused | lost | (all_ & o["own"] - d["own"] if TAKES else NONE); return lost      # and what had been given up here and those have is wanted again: that is what was answered
def unproved(e, m):
    """Just taken over from Steam and not asked since: these say nothing of where they come from, so the first sync asks (2.3, "reading", the third kind)."""
    if e["young"]: e.update(knows=m, base=NONE, me=NONE, start=NONE, chain=False, before=NONE, same=NONE, slept=False, woke=None, hidden=NONE)
def nobody_saw(d, e, over=NONE):
    was, more = unseen(d); e["byhand"] = e["mine"]; e["was"] = (state_of(e), state_of(was), over | more)      # the first before the second: else nobody finds again how it was when a program last looked
def comes(w, n, m):
    """Whether Steam can bring m's saves to n. Where the devices of Steam's go back to older saves, too (TAKES): when m's have come about from what n has in hand, whatever is in them. Else both
    have been changed, and Steam asks its own question: with CONFLICT it has been answered, for m's."""
    d, o = w.d[n], w.d[m]
    return d["marks"] != o["marks"] and (bool(CONFLICT) or (d["st"] in o["anc"] or d["sy"][1] == d["marks"] and d["sy"][0] in o["anc"] if TAKES else d["marks"] < o["marks"]))
def moves(w):
    """st: the last change of what a device has in hand, anc: that and all before it, as Steam goes by them."""
    if not TAKES: yield from moves_(w); return
    for name, t in moves_(w):
        if WAS and isinstance(t, Bad) and str(t).startswith("E:"): continue
        if isinstance(t, W):
            for n in NAMES:
                if t.d[n]["marks"] != w.d[n]["marks"]:
                    if name.startswith("Steam brings "): o = w.d[name[13]]; t.d[n].update(st=o["st"], anc=o["anc"], sy=(o["st"], o["marks"])); t.d[name[13]].update(sy=(o["st"], o["marks"]))
                    else:
                        new = 1 + max(d["st"] for d in w.d.values()); from_ = w.d[name.split("and Steam put ")[1][0]] if "and Steam put " in name else w.d[n]
                        t.d[n].update(st=new, anc=from_["anc"] | {new})
                        if from_ is not w.d[n]: t.d[n].update(sy=(from_["st"], from_["marks"])); t.d[name.split("and Steam put ")[1][0]].update(sy=(from_["st"], from_["marks"]))
        yield name, t
def moves_(w):
    for n in NAMES:
        d = w.d[n]; t = w.copy()
        def steps(what, go):
            t = w.copy()
            try:
                for s in go(t): yield f"{what}, stopped after it {s}", t.copy()
                yield what, t
            except Bad as e: yield what, e
        yield from steps(f"{n} syncs", lambda t: sync(t, n))
        if w.plays < PLAYS:
            for seen in ((True, False, "online") if n in w.steam and "?" in d["knows"] and RULES in ("hold", "later", "loose", "guess") else (True, False) if n in w.steam else (True,)):
                t = w.copy(); t.plays += 1; e = t.d[n]
                if seen: from_queued(t, n, e)
                if seen and n not in w.old and not e["chain"]:
                    e["base"] = e["marks"]; e["me"] = e["start"] = NONE; e["chain"] = True; e["slept"] = False; e["woke"] = None     # this start is seen, though nobody may have seen how it came about. What was seen on waking in an earlier session is no start any more
                    old_ = F(f"#{i}" for i, v in w.v.items() if v[1] == e["marks"] and (f"#{i}" in e["knows"] or f"#{i}" in e["there"])) if KNOWNSTART and n not in w.steam and e["swap"] and not is_past(t, n, e["marks"], True) else NONE
                    if old_: e["me"] = old_; e["start"] = NONE.union(*[w.v[int(x[1:])][2] for x in old_]); e["knows"] = F(x for x in e["knows"] if x[0] not in "#!") | e["start"]      # an older version that somebody has put here by hand: seen when the game began, so this session goes on from that one (2.2), and says no more than that one does
                if seen == "online": aware(t, n, reads(t, n))         # what was there when the game began: known by its contents the moment the game has ended
                if seen == "online" and "?" in e["knows"]: continue
                m = F([f"{n.lower()}{t.plays}" + "~" * (n in w.old)]); e["same"] = NONE; e["before"] = None if seen and n not in w.old else NONE      # 1.1.1 and a Switch don't watch
                e["knows"] = (e["knows"] | m) if seen else m; e["base"] = e["base"] if seen else NONE; e.update({} if seen else dict(me=NONE, start=NONE, slept=False, woke=None, hidden=NONE)); e["chain"] = bool(seen) and n not in w.old; e["marks"] = e["marks"] | m; e["own"] = e["own"] | m; e["asked"] = None; e["want"] = None; e["again"] = False; e["last"] = NONE; e["unsent"] = n not in w.old; e["ends"] = e["ends"] | {tuple(sorted(e["marks"]))}; e["older"] = (e.get("older") or NONE) - {tuple(sorted(e["marks"]))}
                if n in w.old: nobody_saw(d, e)
                yield f"{n} plays{', unseen' if not seen else ', and is online when that ends' if seen == 'online' else ''}", t
                if QUEUE and n in w.old and e["at"] and len(e["at"]) == 2: q = t.copy(); q.d[n]["at"] = e["at"] + ("waits", (as_is(e),)); yield f"{n} plays, and is offline when that ends", q      # it waits as a version of its own, and goes up beside whatever is there by then
                if n in w.steam and seen is True:
                    # The device sleeps in the middle of it. Then Steam may put other saves in, and says nothing. The one that watches looks on waking: often
                    # the game has saved by then, and there is nothing to be seen from it.
                    e = t.copy(); e.d[n].update(dict(knows=m, base=NONE, me=NONE, start=NONE, chain=False, before=NONE) if RULES == "nap" else dict(slept=RULES != "list")); yield f"{n} plays, and slept in between", e
                    for o_ in NAMES:
                        if o_ != n and o_ in w.steam and comes(w, n, o_):
                            for woke in (w.d[o_]["marks"], None):
                                e = t.copy(); o = w.d[o_]; e.d[n].update(slept=True, woke=woke, hidden=NONE if woke else d["start"], marks=o["marks"] | m, own=o["own"] | m, gone=o["gone"] | in_steam(e, w, d, o))
                                e.d[n]["hidnew"] = F(x for x in o["knows"] if x[0] == "!" and x[:4] != "!off" and not any(x in v[2] for v in w.v.values()))      # what a user has decided there and no version tells of yet: as long as none does, nobody can know what he has given up, also when somebody else had once given up a part of it for others
                                e.d[n].update(hid=(d["own"] - o["own"]) & o["gone"] | (d["hid"] if d["slept"] else NONE) if SLEPTBACK else NONE, hid2=d["hid2"] if d["slept"] else NONE, hid3=F((x, y) for x in (o["marks"] | o["gone"]) - d["marks"] if "^<" in x for y in told_of(w, d["marks"], d["own"], d["gone"]) - o["own"]) | (d["hid3"] if d["slept"] else NONE))      # what somebody has given up over there: see nobody_told. Seen on waking: the same only when the cloud doesn't have these by the time this goes up
                                if SLEPTBACK and WOKE6 and woke and CONFLICT and not d["marks"] < o["marks"]: e.d[n]["hid2"] = e.d[n]["hid2"] | {(tuple(sorted(o["marks"])), tuple(sorted(o["marks"] - d["marks"] | (F(x for x in o["own"] - d["own"] if x[:5] == "kept-") if OWNWINDOW else NONE))), None)}
                                if SLEPTBACK and not woke:
                                    was_ = any(v[1] == o["marks"] for i, v in w.v.items() if f"#{i}" in d["there"])
                                    if CONFLICT and not d["marks"] < o["marks"] and (was_ or not any(v[1] == o["marks"] for v in w.v.values())): e.d[n]["hid2"] = e.d[n]["hid2"] | {(tuple(sorted(o["marks"])), tuple(sorted(o["marks"] - d["marks"] | (F(x for x in o["own"] - d["own"] if x[:5] == "kept-") if OWNWINDOW else NONE))), was_)}      # both had been changed, and Steam's own question was answered for those that had been there before this one's last session: rule "past" goes by Steam putting in nothing older
                                if RULES == "list" and not woke: e.d[n].update(knows=m, base=NONE, me=NONE, start=NONE, chain=False, before=NONE, slept=False, hidden=NONE)      # Steam's own list says that it has put something in
                                yield f"{n} plays, slept, and Steam put {o_}'s saves in meanwhile, {'seen on waking' if woke else 'which nobody saw'}", e
            if n not in w.steam and n not in w.old:
                t = w.copy(); t.plays += 1; e = t.d[n]; m = F([f"{n.lower()}{t.plays}~"])
                e["knows"] = e["knows"] | m; e["marks"] = e["marks"] | m; e["own"] = e["own"] | m; e["asked"] = None; e["want"] = None; e["last"] = NONE; e["chain"] = False; e["unsent"] = True; e["before"] = e["same"] = NONE; unproved(e, m)
                nobody_saw(d, e); yield f"{n} plays, and nobody watches", t
            if n not in w.steam:
                if not any("<" in x for x in w.d[n]["marks"]):
                    t = w.copy(); t.plays += 1; e = t.d[n]; m = F([f"{n.lower()}{t.plays}<" + "|".join(sorted(e["marks"]))])
                    e["gone"] = told_of(t, e["marks"], e["own"], e["gone"], OWNBOOK); e["knows"] = e["knows"] | m; e["marks"] = m; e["own"] = m; e["asked"] = None; e["want"] = None; e["last"] = NONE; e["chain"] = False; e["unsent"] = n not in w.old; e["swap"] = True; e["before"] = e["same"] = NONE; unproved(e, m)
                    nobody_saw(d, e); yield f"{n} plays anew, the saves were gone and nobody watches", t
            if ANEW and n not in w.old and sum(x.count("<") for x in w.d[n]["marks"]) < DEATHS:
                # A program saw that nothing was left, and then this one, begun from nothing. Nobody has given anything up by that: a folder can be lost. As a session nobody saw on a device of Steam's it says nothing of where it comes from
                t = w.copy(); t.plays += 1; e = t.d[n]; m = F([f"{n.lower()}{t.plays}^<" + begun_with(e["marks"])]); lost_ = d["unsent"] and bool(d["marks"] - NONE.union(*[v[1] for v in w.v.values()]))
                e.update(knows=m, marks=m, own=m, base=NONE, me=NONE, start=NONE, chain=False, before=NONE, same=NONE, slept=False, woke=None, hidden=NONE, asked=None, want=None, again=False, last=NONE, mid=None, unsent=True, lost=e["lost"] or lost_)
                e["ends"] = d["ends"] | {tuple(sorted(e["marks"]))}
                yield f"{n} plays anew, and a program has seen that its saves were gone", t
        if d["doing"]:
            t = w.copy()
            try: what = go_on(t, n); yield f"{n} goes on: {what}", t
            except Bad as e: yield f"{n} goes on", e
        if TAKES and n in w.steam and n not in w.taken:
            # The user lets Ludonimbus sync it from now on. What is in hand and isn't what it was last in step with, and nobody saw how it came: asked about once, whatever the history holds; unless it is the newest.
            t = w.copy(); t.steam -= {n}; t.taken |= {n}; e = t.d[n]; e.update(asked=None, want=None, unsent=e["unsent"] or not any(v[1] == e["marks"] for v in w.v.values()) and not (e["pos"] and e["pos"][1] == e["marks"] and e["pos"][0]))
            if RULES != "taken" and ("?" in e["knows"] or e["only"]) and e["base"] == e["marks"]: e.update(chain=False, base=NONE, me=NONE, start=NONE, knows=F([f"s{n.lower()}~"]), before=NONE, same=NONE, slept=False, woke=None, hidden=NONE)
            e["young"] = bool(YOUNG) and not (d["base"] == d["marks"] and "?" not in d["knows"] and not d["only"])      # what it was in step with is still here: from now on only the game and Ludonimbus change it
            if TAKENCHOSE and RULES != "takenchose": t.chose = t.chose | {(n, len(t.cnt[n]) - 1)}
            yield f"{n} is taken over from Steam", t
        if n in "DE" and n not in w.steam: t = w.copy(); t.steam |= {n}; t.ludo |= d["mine"]; t.d[n].update(asked=None, want=None); yield f"{n} is given back to Steam", t
        if n in CLICKS and n in w.old: t = w.copy(); t.old -= {n}; new_ = dict(at=None, asked=None, before=NONE, run=NONE, same=NONE, slept=False, woke=None); new_name(t, n); t.d[n].update(new_); carry(d, t.d[n], lambda x: x.update(new_)); yield f"{n} is updated again", t
        elif n in CLICKS and w.put < PUTS:
            t = w.copy(); t.old |= {n}; t.put += 1; new_ = dict(asked=None, want=None, doing=None, unsent=False); u_ = t.copy(); t.d[n].update(new_, at=old_fields(t, n))
            def back_(x): u_.d[n] = x; x.update(new_, at=old_fields(u_, n))
            carry(d, t.d[n], back_); yield f"{n} is put back on 1.1.1", t
        if n in CLICKS and n not in w.old and len(w.done) < PICKS:
            with_ = [m for m in NAMES if m != n and d["view"][NX[m]] in joined(d["line"], w.files)]
            for m in NAMES:
                if m != n and m not in with_: yield from steps(f"{n}: the user turns on syncing with {m}", lambda t: turn_on(t, n, m))
            if with_: t = w.copy(); turn_off(t, n); yield f"{n}: the user turns it off", t
        for m in NAMES if n in w.steam else ():                         # Steam's own cloud, which says nothing of it to anybody
            if m != n and m in w.steam and comes(w, n, m):
                t = w.copy(); o = w.d[m]; t.d[n].update(marks=o["marks"], own=o["own"], gone=o["gone"] | in_steam(t, w, d, o), mid=None, base=o["marks"], knows=F("?"), lev=NONE, me=NONE, start=NONE, chain=True, swap=False, before=NONE, slept=False, woke=None, hidden=NONE, older=d["ends"]); t.again += carried_back(w, d, o["marks"]); yield f"Steam brings {m}'s saves to {n}", t
        for m, had in ([(m, w.d[m]) for m in NAMES] + ([(f"#{i}", dict(marks=v[1], own=v[3], gone=v[4])) for i, v in way_of(w, n)] if SMALL else [])) if (n not in "DES" or TAKES and n != "S" and n not in w.steam) and len(w.hands) < HANDS else ():   # a card that is put into another device, a stick, two systems on one machine: here they look like something played that nobody watched
            if m != n and d["marks"] != had["marks"]:              # also over what was played here, and older ones over newer ones
                was, over = unseen(d); what = f"somebody copies {m}'s saves to {n} by hand" if m[0] != "#" else f"{n} plays, and the game has come back to {m}"
                if had["marks"] == was["marks"]:                    # as they were when a program last looked: nothing at all to be seen
                    t = w.copy(); t.hands += ((m if m[0] != "#" else n, n),); t.d[n] = dict(was, own=was["own"] - over, gone=was["gone"] - over, **{k: d[k] for k in ("st", "anc", "sy")}); yield what + ", as they were before", t; continue
                t = w.copy(); t.hands += ((m if m[0] != "#" else n, n),); settle(t, F(x for x in d["own"] if x.startswith(f"kept-{n}"))); o = t.d[m] if m[0] != "#" else had; own = F(x for x in o["own"] if x[:5] not in ("kept-", "took-") and not (OFFHERE and x[:4] == "kept")); lost = told_of(w, was["marks"], was["own"], was["gone"], OWNBOOK) - own if BOOK else told_of(w, d["marks"], d["own"], d["gone"], OWNBOOK) - own; t.gave = t.gave | {(o["marks"], lost)}      # from how it was when a program last looked
                t.d[n].update(marks=o["marks"], own=own, gone=((o["gone"] & NONE.union(*[v[3] | v[4] for v in w.v.values()]) if UNTOLD else o["gone"]) | lost) - own, knows=d["knows"] | {f"h{len(t.hands)}~"}, chain=False, swap=True, unsent=n not in w.old and not any(v[1] == o["marks"] and v[0].lstrip("~") in lines_of(w, n) for v in w.v.values()), before=NONE, same=NONE, asked=None, want=None, mid=None, last=NONE if OTHERNOW else d["last"], lost=LOST and (d["lost"] or any(x[0] not in "#!?" for x in unseen(d)[0]["knows"])),
                             left=d["left"] + ((as_new(was),) if n not in w.old and any(x[0] not in "#!?" for x in was["knows"]) and (not d["left"] or d["left"][-1] != as_new(was)) else ()))      # lost: a program has seen something here that isn't uploaded, and now it is gone
                unproved(t.d[n], F([f"h{len(t.hands)}~"])); nobody_saw(d, t.d[n], F(x for x in d["own"] if x.startswith(f"kept-{n}"))); t.truly = t.truly | ({o["marks"]} if m[0] == "#" else NONE); t.again += (o["marks"],); yield what if m[0] != "#" else what + ", and nobody watches", t
                if MIDST and d["chain"] and n not in w.old and n not in w.steam:      # the same while the game is open: the program that watches sees the first and the last of it only
                    e = t.copy(); e.truly = e.truly | {o["marks"]}; was_there = THERE == "2" and any(v[1] == o["marks"] and (f"#{i}" in d["knows"] or f"#{i}" in d["there"]) for i, v in w.v.items()) or THERE == "2" and BESIDE and laid_aside(w, n, o["marks"], lines_of(w, n)) or THERE == "2" and OWNENDS and tuple(sorted(o["marks"])) in d["ends"]      # what the session ended with was there before it: nobody played that. Also when an earlier session since the start ended with it and it was never uploaded
                    e.d[n].update(dict(chain=True, knows=d["knows"] | {f"h{len(t.hands)}~"}, before=NONE, again=True) if was_there and is_past(w, n, o["marks"]) else dict(sawit=o["marks"]) if was_there else dict(chain=True, knows=d["knows"] | {f"h{len(t.hands)}~"}, before=None, ends=d["ends"] | {tuple(sorted(o["marks"]))}, mid=(o["marks"], d["marks"] | (d["mid"][1] if d["mid"] else NONE)))); yield what + ", while the game is open" if m[0] != "#" else what, e
        if (n not in "DES" or TAKES and n != "S") and BACKS and sum(x[0] == n for x in w.went) == 0 and len(w.went) < BACKS:
            w1 = w.copy()                                             # it takes out of the list what it has just read, and hasn't sent it yet
            if n not in w.old: read_folders(w1, n)
            u = reads(w1, n); hs = tuple(w1.heads(u))
            for i in sorted({w1.v[i][1]: i for i in (*w1.beside(u, True), *w1.on(u))}.values()):
                if w1.v[i][1] != d["marks"]:
                    t = w1.copy(); t.went += ((n, i),); e = t.d[n]; e["asked"] = e["want"] = None
                    what = f"{n}: the user goes back to {'|'.join(sorted(x.split('<')[0] for x in w1.v[i][1]))}"
                    try:                                           # with a rule left out this can go wrong at once
                        if real(w, n):                             # it has to reach the cloud for that; what waits goes up first
                            if len(e["at"]) > 2: send_waiting(t, n, u)
                            if t.heads(u) == (i,): only_here(t, n, i)
                            else: choose(t, n, tuple(t.heads(u)) + (i,), len(t.heads(u)), u, back=True); put(t, n, e["line"], u, asked=True, parent=i, origin=i)
                        else: choose(t, n, hs + (i,), len(hs), u, back=True)
                    except Bad as e_: yield what, e_; continue
                    yield what, t
                    if not real(w, n):                              # without network: all it goes by is what this device has seen
                        t = w.copy(); hid = {j: x for j, x in t.v.items() if x[0].lstrip("~") in u and f"#{j}" not in d["knows"] | d["there"]}
                        if hid and i in t.v and i not in hid:
                            t.v.update({j: ("?" + x[0], *x[1:]) for j, x in hid.items()}); t.went += ((n, i),); e = t.d[n]; e["asked"] = e["want"] = None
                            if t.on(u):
                                h_ = tuple(t.heads(u))
                                try: choose(t, n, h_ + (i,), len(h_), u, back=True)
                                except Bad as e_: yield what + ", offline", e_; continue
                                t.v.update({j: hid[j][:1] + t.v[j][1:] for j in hid}); yield what + ", offline", t
        if real(w, n) and w.forgot < FORGET and d["at"][0] >= 0 and len(d["at"]) == 2:
            t = w.copy(); t.forgot += 1; t.d[n].update(at=(-2, NONE), asked=None)
            if UNLOOKED: carry(d, t.d[n], lambda x: x.update(at=(-2, NONE), asked=None))      # that is no look at the saves
            yield f"{n}: the game is removed and added again", t
        t = w.copy()
        if n not in w.old and (look(t, n) or RULES == "daily" and d["over"]): yield f"{n} looks at the devices' files", t
        if d["asked"]:
            for pick in ["mine"] + list(range(len(d["asked"]))): yield from steps(f"{n} picks {pick}", lambda t: answer(t, n, pick))

    if len(w.bin) < BINS:                                           # a user deletes what lies beside the history
        for i, x in w.v.items():
            if x[0][0] == "~" and i != max(w.v): t = w.copy(); del t.v[i]; del t.x[i]; t.bin += ((i, x[0][1:], x[1], not x[2]),); yield f"the user deletes #{i} from beside the history", t
    if w.cleared < CLEARS:                                          # what is no longer the newest anywhere isn't kept for ever
        top = {h for l in {x[0] for x in w.v.values() if x[0][0] != "~"} for h in newest_of(tuple(w.on([l]).items()))} | {max(w.v)}
        top |= {i for d in w.d.values() for r in d["doing"] or () if r[0] == "saves" for i in r[1] or ()}      # what a user has just chosen from was noted then
        if STEAMOLD: top -= {i for n, d in w.d.items() if n in w.steam for i in w.v if f"#{i}" in d["mine"] and w.v[i][0][0] != "~" and any(j > i and w.v[j][0] == w.v[i][0] and f"#{j}" in d["mine"] for j in w.v) and (STEAMOLD != "based" or not any(f"#{i}" in x["me"] for m, x in w.d.items() if m != n))}      # 2.4: a newest one of a device that Steam keeps isn't kept for ever once that device has uploaded a later one
        for i in w.v:
            if i not in top: t = w.copy(); t.wiped = t.wiped | (F([(i, tuple(sorted(w.v[i][1] | (w.v[i][4] if WIPEDALL else NONE))))]) if w.v[i][0][0] == "~" and not w.v[i][2] else NONE); del t.v[i]; del t.x[i]; t.cleared += 1; yield f"#{i} is cleared out of the cloud", t

def told():
    return (f"questions in all endings: {ASKED[0]}, endings with switches: {ORDERED[0]}, of them as in no order one after the other: {ALONE[0]}"
            + (f", where the one with 1.1.1 hasn't got what its group has: {BEHIND[0]} of {BEHIND[1]}" if BEHIND[1] else "") + (f", 1.1.1 itself took two newest with the same contents for one and went over a choice: {TWINS111[0]}" if TWINS111[0] else "") + (f", gone over because nobody could know that it had been copied in: {UNSEEN[0]}" if UNSEEN[0] else "") + (f", ended as it had been before and went up: {AGAIN[0]}" if AGAIN[0] else "") + (f", older saves put back and asked about: {PUT[0]}" if PUT[0] else "") + (f", had come back to them before: {PASTS[0]}" if PASTS[0] else "") + (f", counted on under another name: {RENAMED[0]}, names of one device at most: {RENAMED[1] + 1}, own ones covered by the numbers: {COVERED[0]}" if RENAMED[0] or COVERED[0] else ""))
def kind(text): return text.split(":")[1].strip() if ": " in text[:4] else text.split(" ", 1)[1] if text[1] == " " else text
def main():
    start = W(); seen = {hash(start.key())}; todo = [(start, ())]; bad = collections.OrderedDict(); n = ends = 0; t0 = time.time()
    def trouble(path, text): bad.setdefault(kind(text), [0, path, text])[0] += 1
    for depth in range(DEPTH):
        nxt = []; cut = False
        for w, path in todo:
            if time.time() - t0 > LIMIT: cut = True; break
            for name, t in moves(w):
                n += 1
                if isinstance(t, Bad): trouble(path + (name,), str(t)); continue
                k = hash(t.key())
                if k in seen: continue
                seen.add(k); p = path + (name,)
                for left in LEFT:
                    for picks in (("mine",), (0,), ("mine", 0)):
                        ends += 1
                        try: out = finish(t, picks, left)
                        except Bad as e: out = [str(e)]
                        if out: trouble(p + (f"then {'/'.join(left)} go on, the user picks {'/'.join(map(str, picks))}",), out[0])
                if depth + 1 < DEPTH: nxt.append((t, p))
        todo = nxt
        print(f"{RULES}, {WORLD}, {PICKS} switches at most{f', {PUTS} x put back on 1.1.1' if PUTS else ''}: {depth + 1} in a row{' (cut short)' if cut else ''}: {len(seen)} states, {n} moves, {ends} endings, {time.time() - t0:.0f} s, kinds of trouble: {len(bad)}, {told()}", flush=True)
        if cut: break
    for k, (c, p, e) in bad.items(): print(f"  {c:6} x {e}\n           " + "\n           ".join(p))
if __name__ == "__main__": main()
