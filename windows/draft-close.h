#pragma once

class DraftCloseState {
public:
    void changed() { dirty = true; }
    void saveFinished(bool acknowledged)
    {
        if (acknowledged) locked();
    }
    bool requestClose()
    {
        awaitingChoice = dirty;
        return !dirty;
    }
    bool confirming() const { return awaitingChoice; }
    void keepOpen() { awaitingChoice = false; }
    bool canDiscard(bool savePending) const { return awaitingChoice && !savePending; }
    void locked()
    {
        dirty = false;
        awaitingChoice = false;
    }

private:
    bool dirty = false;
    bool awaitingChoice = false;
};
