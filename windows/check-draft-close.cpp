#include "draft-close.h"

#include <cstdlib>
#include <iostream>

namespace {
void Require(bool result, const char* message)
{
    if (result) return;
    std::cerr << message << '\n';
    std::exit(EXIT_FAILURE);
}
}

int main()
{
    DraftCloseState state;
    Require(state.requestClose(), "clean window closes without confirmation");
    state.changed();
    Require(!state.requestClose() && state.confirming(), "unsaved work asks for confirmation");
    Require(!state.requestClose(), "repeated close never accepts discard");
    Require(!state.canDiscard(true), "an in-flight explicit save must settle before discard");
    state.keepOpen();
    Require(!state.confirming() && !state.canDiscard(false), "cancel clears the pending choice");
    Require(!state.requestClose(), "cancel leaves pending work dirty");
    state.saveFinished(false);
    Require(state.confirming(), "failed save leaves the confirmation pending");
    Require(state.canDiscard(false), "explicit discard allows close");
    state.locked();
    Require(state.requestClose(), "closed session leaves no dirty state");

    state.changed();
    Require(!state.requestClose(), "new edit asks before close");
    state.saveFinished(true);
    Require(!state.confirming() && !state.canDiscard(false) && state.requestClose(),
            "acknowledged save clears dirty state without discarding");
    state.changed();
    Require(!state.requestClose(), "edited saved session asks before close again");
    state.locked();
    Require(!state.confirming() && !state.canDiscard(false) && state.requestClose(),
            "security lock clears the choice without requiring confirmation");
    return EXIT_SUCCESS;
}
