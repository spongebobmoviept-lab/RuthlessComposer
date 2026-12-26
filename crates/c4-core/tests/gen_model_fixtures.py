#!/usr/bin/env python3
"""Writes tests/fixtures/model_parity.json: what the Python engine's decoders make of a
made-up project, for tests/model_parity.rs to compare the Rust decoders against.

    python3 tests/gen_model_fixtures.py          # rewrite the fixture
    python3 tests/gen_model_fixtures.py --check  # fail if it is out of date

All names and ids below are invented. No real project data belongs in this file.
"""
import json, os, sys
import xml.etree.ElementTree as ET

HERE = os.path.dirname(os.path.abspath(__file__))
ENGINE = os.path.abspath(os.path.join(HERE, "..", "..", "..", "..", "engine"))
sys.path.insert(0, ENGINE)
import program_model as pm  # noqa: E402
import agents_os4  # noqa: E402

E = lambda s: s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")

CODE = """<c4soap name="GetAllCodeItems" result="1"><event_mgr>
<event><deviceid>31</deviceid><eventid>4</eventid><codeitem><id>1</id><device>0</device><type>1</type><display></display>
 <subitems>
  <codeitem><id>10</id><device>40</device><type>1</type><display>Turn NAME on, not VNAME or NAME2</display>
    <cmdcond><devicecommand owneridtype="" owneriditem="-1"><command>ON</command><params></params></devicecommand></cmdcond>
    <enabled>True</enabled></codeitem>
  <codeitem><id>11</id><device>40</device><type>1</type><display></display>
    <cmdcond><devicecommand owneridtype="device" owneriditem="40"><command>SET_LEVEL</command><params>
      <param><name>LEVEL</name><value type="INTEGER"><static>60</static></value></param>
      <param><name>TEXT</name><value type="STRING"><variable><deviceid>100001</deviceid><variableid>1005</variableid></variable></value></param>
    </params></devicecommand></cmdcond><enabled>False</enabled></codeitem>
  <codeitem><id>12</id><device>100001</device><type>2</type>
    <display>#!"If {VNAME} is {VNAME2}";VNAME="VNAME:100001,1005";VNAME2="VNAME:100001,1999"</display>
    <cmdcond><deviceconditional owneridtype="variable" owneriditem="1005" name="=="><param name="value" type="int">2</param></deviceconditional></cmdcond>
    <subitems>
      <codeitem><id>13</id><device>100001</device><type>1</type><display></display>
        <cmdcond><devicecommand owneridtype="variable" owneriditem="1005" name="="><param name="value" type="int">1</param></devicecommand></cmdcond>
        <enabled>True</enabled></codeitem>
      <codeitem><id>14</id><device>40</device><type>2</type><display></display>
        <cmdcond><deviceconditional owneridtype="" owneriditem="-1"><name>LOAD_ON</name></deviceconditional></cmdcond>
        <subitems><codeitem><id>15</id><device>3</device><type>1</type><display>Activate A &amp; B on NAME</display>
          <cmdcond><devicecommand owneridtype="agent" owneriditem="7"><command>ACTIVATE_SCENE</command><params>
          <param><name>SCENE_ID</name><value type="INTEGER"><static>7</static></value></param></params></devicecommand></cmdcond>
          <enabled>True</enabled></codeitem></subitems>
        <enabled>True</enabled></codeitem>
    </subitems><enabled>True</enabled></codeitem>
  <codeitem><id>16</id><device>100001</device><type>4</type><display></display>
    <subitems><codeitem><id>17</id><device>999</device><type>1</type><display>Stop NAME</display><enabled>True</enabled></codeitem>
      <codeitem><id>18</id><device>40</device><type>7</type><display></display><enabled>True</enabled></codeitem></subitems>
    <enabled>True</enabled></codeitem>
 </subitems><enabled>True</enabled></codeitem></event>
<event><deviceid>40</deviceid><eventid>2</eventid><codeitem><id>2</id><device>0</device><type>1</type><display></display><enabled>True</enabled></codeitem></event>
<event><deviceid>40</deviceid><eventid>9</eventid><codeitem><id>3</id><device>0</device><type>1</type><display></display>
 <subitems><codeitem><id>20</id><device>31</device><type>1</type><display></display>
   <cmdcond><devicecommand owneridtype="" owneriditem="-1"><params><param><name></name><value type="STRING">plain</value></param></params></devicecommand></cmdcond>
   <enabled>True</enabled></codeitem></subitems><enabled>True</enabled></codeitem></event>
</event_mgr></c4soap>"""

AL_STATE = ("<adv_scenes><AdvScene><name>Evening</name><scene_id>4</scene_id><all_members>"
            "<AdvSceneMember><device_id>40</device_id><all_elements><element><level>60</level><levelRate>500</levelRate></element>"
            "</all_elements></AdvSceneMember><AdvSceneMember><device_id>41</device_id><all_elements><element><level>0</level>"
            "</element></all_elements></AdvSceneMember></all_members></AdvScene>"
            "<AdvScene><name>All Off</name><scene_id>5</scene_id><all_members/></AdvScene></adv_scenes>")
SCHED = ("<entries><entry><eventid>7</eventid><description>Morning</description><enabled>True</enabled>"
         "<start><offset>1</offset><offset_minutes>-30</offset_minutes></start>"
         "<repeat><frequency>2</frequency><daymask>42</daymask></repeat></entry>"
         "<entry><eventid>8</eventid><description>Night</description><enabled>False</enabled>"
         "<start><offset>0</offset><offset_minutes>0</offset_minutes></start>"
         "<repeat><frequency>1</frequency><daymask>127</daymask></repeat></entry></entries>")
TIMERS = '<timers><timer id="1" name="Porch" timeval="60000" repeating="True"/><timer id="2" name="Fan" timeval="5000" repeating="False"/></timers>'
INTERCOM = "<intercom_agent><device><room>Kitchen</room><deviceId>70</deviceId></device><device><room></room><deviceId>71</deviceId></device></intercom_agent>"
LUA = ("<lua_gen_persisting><properties><property><name>Enabled Actions</name><value>a,b</value></property>"
       "<property><name>Agent Version</name><value>12</value></property></properties>"
       "<JSONPersistentData>" + E('{"ROUTINES":{"r1":{"name":"Leave"}}}') + "</JSONPersistentData></lua_gen_persisting>")

ITEMS = f"""<c4soap name="GetItems" result="1"><systemitems>
<item><id>1</id><name>Example Project</name><type>1</type><subitems>
 <item><id>31</id><name>Keypad</name><type>7</type>
   <events><event><id>4</id><name>Button Pressed</name><description>When NAME button is pressed</description></event>
           <event><id>5</id><name>Released</name><description></description></event></events></item>
 <item><id>40</id><name>Lamp</name><type>7</type><itemdata><config_data_file>light_v2.c4i</config_data_file></itemdata></item>
 <item><id>41</id><name>Sconce &amp; Co</name><type>7</type></item>
 <item><id>3</id><name>Advanced Lighting</name><type>9</type>
   <itemdata><config_data_file>control4_agent_adv_lighting.c4i</config_data_file></itemdata><state>{E(E(AL_STATE))}</state></item>
 <item><id>100100</id><name>Scheduler</name><type>9</type>
   <itemdata><config_data_file>control4_agent_scheduler.c4i</config_data_file></itemdata>
   <state_values><value name="entry_data">{E(E(SCHED))}</value></state_values></item>
 <item><id>9</id><name>Timer</name><type>9</type><state>{E(E(TIMERS))}</state></item>
 <item><id>12</id><name>Intercom</name><type>9</type><state>{E(E(INTERCOM))}</state></item>
 <item><id>50</id><name>Routines</name><type>9</type>
   <itemdata><config_data_file>agent-routines.c4z</config_data_file></itemdata><state>{E(E(LUA))}</state>
   <state_values><value name="Counter">{E('{":index:1":{":number:":5},":index:2":"x"}')}</value>
     <value name="Blob">QUJDREVGR0hJSktMTU5PUA==</value></state_values></item>
 <item><id>51</id><name>Mystery</name><type>9</type><state>&lt;odd&gt;&lt;x/&gt;&lt;/odd&gt;</state></item>
</subitems></item></systemitems></c4soap>"""

VARS = """<c4soap name="GetVariables" result="1"><variables>
<variable deviceid="100001" variableid="1005" name="Mode" type="2">1</variable>
<variable><deviceid>100001</deviceid><id>1006</id><name>Other</name></variable>
</variables></c4soap>"""


def generate():
    code, items, variables = ET.fromstring(CODE), ET.fromstring(ITEMS), ET.fromstring(VARS)
    names = {i.findtext("id"): i.findtext("name") for i in items.iter("item") if i.find("type") is not None}
    varnames = pm._var_name_map(variables)
    eventnames = pm.event_name_map(items)
    events = pm.decode_events(code)
    events_all = pm.decode_events(code, include_empty=True)
    agents = pm.decode_agents(items)
    os4 = agents_os4.decode_os4_agents(items)
    return {
        "_about": "Generated by tests/gen_model_fixtures.py from the Python engine. Do not edit by hand.",
        "code_xml": CODE, "items_xml": ITEMS, "variables_xml": VARS,
        "render": pm.render(events, names, varnames, eventnames),
        "render_bare": pm.render(events_all),
        "event_count": len(events), "event_count_all": len(events_all),
        "step_counts": [e["step_count"] for e in events],
        "var_names": varnames,
        "event_names": [[k[0], k[1], v] for k, v in sorted(eventnames.items())],
        "agents_render": pm.render_agents(agents, names),
        "agents_classic": [{"id": a["id"], "kind": a["kind"]} for a in agents],
        "agents_os4": [{k: a.get(k) for k in ("id", "kind", "config", "store", "agent_version", "routine_count",
                                              "routines", "state_root", "state_value_names", "opaque_values")} for a in os4],
        "values": [[t, agents_os4.decode_value(t)] for t in (
            '{"a":{":index:2":"b",":index:1":{":boolean:":true}}}', "True", "2.0.0.0", "", "   ",
            "QUJDREVGR0hJSktMTU5PUA==", "abcdefghijklmnopqrstuvwxyz", "https://example.invalid/x?y=1", "[1,{\":number:\":2}]")],
    }


def main():
    out = os.path.join(HERE, "fixtures", "model_parity.json")
    text = json.dumps(generate(), indent=1, ensure_ascii=True, sort_keys=True) + "\n"
    if "--check" in sys.argv:
        current = open(out).read() if os.path.exists(out) else ""
        if current != text:
            print("fixture is out of date: run python3 tests/gen_model_fixtures.py")
            sys.exit(1)
        print("fixture is up to date")
        return
    with open(out, "w") as f:
        f.write(text)
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
